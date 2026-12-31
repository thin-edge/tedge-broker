//! What must hold when a disk is full, a file is damaged, the power fails or
//! a client goes away, and the counters that clients rely on

use super::tests::*;
use super::*;
use pretty_assertions::assert_eq;
use std::collections::HashSet;

impl TestEngine {
    fn with_sync_interval(interval: Duration) -> Self {
        let mut t = TestEngine::new();
        t.config.sync_interval = Some(interval);
        t.engine = Engine::open(t.config.clone(), t.router.clone(), Arc::default()).unwrap();
        t
    }

    /// The process is killed: nothing is saved
    fn crash(&mut self) {
        self.crash_and(|_| {});
    }

    /// Changes the files while the broker is down after a crash
    fn crash_and(&mut self, change: impl FnOnce(&Utf8Path)) {
        for (_, stream) in std::mem::take(&mut self.engine.streams) {
            std::mem::forget(stream);
        }
        change(&self.config.store_dir.join("jetstream"));
        self.engine =
            Engine::open(self.config.clone(), self.router.clone(), Arc::default()).unwrap();
    }

    fn file(&self, path: &str) -> Utf8PathBuf {
        self.config.store_dir.join("jetstream").join(path)
    }

    fn listen(&self, subject: &str) {
        self.router.interest.lock().unwrap().insert(subject.into());
    }

    fn messages(&mut self, stream: &str) -> u64 {
        info(self, stream)["state"]["messages"].as_u64().unwrap()
    }

    fn consumer(&mut self, stream: &str, name: &str) -> Value {
        self.request(&format!("CONSUMER.INFO.{stream}.{name}"), Value::Null)
    }

    fn pending(&mut self, stream: &str, name: &str) -> u64 {
        self.consumer(stream, name)["num_pending"].as_u64().unwrap()
    }

    fn store(&mut self, stream: &str) -> &mut crate::store::StreamStore {
        &mut self.engine.streams.get_mut(stream).unwrap().store
    }

    /// Ticks for a while, as the engine does
    fn run_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
            self.engine.tick();
        }
    }
}

const FIRST_SEGMENT: &str = "msgs/00000000000000000001.seg";

fn stream(t: &mut TestEngine, config: Value) {
    create_stream(t, config);
}

fn durable(t: &mut TestEngine, stream: &str, name: &str, mut config: Value) -> Value {
    config["durable_name"] = json!(name);
    if config.get("ack_policy").is_none() {
        config["ack_policy"] = json!("explicit");
    }
    let created = create_consumer(t, stream, config);
    assert!(created.get("error").is_none(), "{created}");
    created
}

fn msg_id(id: &str) -> String {
    format!("NATS/1.0\r\nNats-Msg-Id: {id}\r\n\r\n")
}

fn payloads(messages: &[(String, String)]) -> Vec<&str> {
    messages.iter().map(|(payload, _)| &payload[..]).collect()
}

// --- Writing fails

#[test]
fn a_publish_that_cannot_be_written_is_refused_also_when_repeated() {
    for sync_interval in [None, Some(Duration::from_secs(60))] {
        let mut t = TestEngine::new();
        t.config.sync_interval = sync_interval;
        t.engine = Engine::open(t.config.clone(), t.router.clone(), Arc::default()).unwrap();
        stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
        stream(&mut t, json!({"name": "O", "subjects": ["o"]}));
        assert_eq!(t.publish("s", None, "1")["seq"], 1);
        t.store("S").fail_writes();
        for _ in 0..2 {
            let refused = t.publish("s", Some(&msg_id("a")), "2");
            assert_eq!(refused["error"]["code"], 503, "{refused}");
            assert_eq!(error_code(&refused), 10077);
        }
        // Another stream is not affected
        assert_eq!(t.publish("o", None, "1")["seq"], 1);
        t.store("S").space_returns();
        let ack = t.publish("s", Some(&msg_id("a")), "2");
        assert_eq!(ack.get("error"), None, "{ack}");
        // What was acknowledged is there after a crash
        t.crash();
        assert_eq!(t.messages("S"), 2);
    }
}

#[test]
fn consumed_messages_are_removed_once_the_disk_allows_it_again() {
    for (retention, ack_policy) in [("workqueue", "explicit"), ("interest", "all")] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s"], "retention": retention}),
        );
        durable(&mut t, "S", "c", json!({"ack_policy": ack_policy}));
        t.store("S").set_segment_size(1);
        for i in 1..=4 {
            t.publish("s", None, &i.to_string());
        }
        let got = t.fetch("S", "c", 4);
        let refused = t.store("S").refuse_deletes();
        for (_, ack) in &got[..3] {
            t.send(ack, None, None, "+ACK");
        }
        t.engine.tick();
        assert_eq!(t.messages("S"), 4, "{retention}");
        assert_eq!(t.consumer("S", "c")["num_ack_pending"], 1, "{retention}");

        drop(refused);
        t.engine.tick();
        assert_eq!(t.messages("S"), 1, "{retention}");
    }
}

#[test]
fn consumed_messages_make_room_although_no_segment_can_be_started() {
    for retention in ["workqueue", "interest"] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s"], "retention": retention}),
        );
        durable(&mut t, "S", "c", json!({}));
        // Each message fills a segment
        t.store("S").set_segment_size(1);
        for i in 1..=6 {
            t.publish("s", None, &i.to_string());
        }
        let got = t.fetch("S", "c", 6);
        let full = t.store("S").refuse_new_files();
        let refused = t.publish("s", None, "7");
        assert_eq!(refused["error"]["code"], 503, "{refused}");
        for (_, ack) in &got {
            t.send(ack, None, None, "+ACK");
        }
        assert_eq!(t.messages("S"), 0, "{retention}");
        for i in 1..=5 {
            let file = t.file(&format!("S/msgs/{i:020}.seg"));
            assert!(!file.exists(), "{retention}: {file}");
        }
        drop(full);
        assert_eq!(t.publish("s", None, "7")["seq"], 7);
        t.crash();
        assert_eq!(payloads(&t.fetch("S", "c", 2)), ["7"], "{retention}");
    }
}

#[test]
fn the_last_value_stays_while_a_new_one_cannot_be_written() {
    // Replaced by the limit for a subject, or with a purge that keeps the new one
    let purges = [
        None,
        Some(json!({"filter": "kv.a", "keep": 1})),
        Some(json!({"filter": "kv.a", "seq": 3})),
    ];
    for purge in purges {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        let limit = if purge.is_some() { -1 } else { 1 };
        stream(
            &mut t,
            json!({"name": "KV", "subjects": ["kv.*"], "max_msgs_per_subject": limit}),
        );
        t.store("KV").set_segment_size(1);
        t.publish("kv.a", None, "1");
        t.publish("kv.b", None, "1");
        t.store("KV").sync().unwrap();
        // The new value still fits into the segment, but fills it
        let size = t.store("KV").file_bytes_from(2) + 1;
        t.store("KV").set_segment_size(size);
        t.store("KV").fail_writes();
        let last = t.store("KV").state().last_seq;
        let next = t.file(&format!("KV/msgs/{:020}.seg", last + 2));
        std::fs::create_dir(&next).unwrap();
        let refused = t.publish("kv.a", None, "2");
        assert!(refused["error"].is_object(), "{refused}");
        if let Some(purge) = purge {
            let refused = t.request("STREAM.PURGE.KV", purge);
            assert!(refused["error"].is_object(), "{refused}");
        }
        t.crash_and(|_| std::fs::remove_dir(&next).unwrap());
        let got = t.request("STREAM.MSG.GET.KV", json!({"last_by_subj": "kv.a"}));
        assert_eq!(got["message"]["seq"], 1, "{got}");
    }
}

#[test]
fn a_message_without_interest_leaves_nothing_although_no_segment_can_be_started() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s", "o"], "retention": "interest"}),
    );
    durable(&mut t, "S", "c", json!({"filter_subject": "s"}));
    t.publish("s", None, "1");
    // What takes the place of the next one fills the segment
    let size = t.store("S").file_bytes_from(1) + 1;
    t.store("S").set_segment_size(size);
    let full = t.store("S").refuse_new_files();
    assert_eq!(t.publish("o", None, "2")["seq"], 2);
    assert_eq!(t.messages("S"), 1);
    drop(full);
    t.crash();
    assert_eq!(t.messages("S"), 1);
}

#[test]
fn messages_can_be_deleted_although_no_segment_can_be_started() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(&mut t, json!({"name": "S", "subjects": ["s", "o"]}));
    t.store("S").set_segment_size(1);
    for i in 1..=4 {
        t.publish("s", None, &i.to_string());
    }
    t.publish("o", None, "5");
    let full = t.store("S").refuse_new_files();
    let deleted = t.request("STREAM.MSG.DELETE.S", json!({"seq": 1}));
    assert_eq!(deleted["success"], true, "{deleted}");
    let purged = t.request("STREAM.PURGE.S", json!({"filter": "s"}));
    assert_eq!(purged["purged"], 3, "{purged}");
    drop(full);
    t.crash();
    assert_eq!(t.store("S").state().first_seq, 5);
}

#[test]
fn a_consumer_is_not_saved_while_its_messages_cannot_be_removed() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(
        &mut t,
        json!({"name": "W", "subjects": ["w"], "retention": "workqueue"}),
    );
    durable(&mut t, "W", "c", json!({}));
    t.store("W").set_segment_size(1);
    t.publish("w", None, "1");
    t.publish("w", None, "2");
    let got = t.fetch("W", "c", 1);
    let refused = t.store("W").refuse_deletes();
    // Nor is the ack confirmed
    t.send(&got[0].1, Some("confirm"), None, "+ACK");
    assert!(replies_to(&t.take(), "confirm").is_empty());
    let stream = t.engine.streams.get_mut("W").unwrap();
    stream.set_consumers_aside();
    stream.tick(t.router.as_ref(), true);
    t.crash_and(|_| drop(refused));
    // Otherwise the first message would stay, and nobody would get it
    assert_eq!(payloads(&t.fetch("W", "c", 2)), vec!["1", "2"]);
}

#[test]
fn a_consumed_message_that_cannot_be_read_does_not_hold_up_the_others() {
    for retention in ["workqueue", "interest"] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s"], "retention": retention}),
        );
        durable(&mut t, "S", "c", json!({}));
        t.store("S").set_segment_size(1);
        for i in 1..=6 {
            t.publish("s", None, &i.to_string());
        }
        let got = t.fetch("S", "c", 6);
        t.engine.tick();
        // Stands in for a bad block: its index is not in memory any more
        let first = t.file("S/msgs/00000000000000000001.seg");
        std::fs::remove_file(&first).unwrap();
        std::fs::create_dir(&first).unwrap();
        t.send(&got[0].1, None, None, "+ACK");
        t.engine.tick();
        t.take();
        t.send(&got[1].1, Some("confirm"), None, "+ACK");
        assert_eq!(replies_to(&t.take(), "confirm").len(), 1, "{retention}");
        assert_eq!(t.consumer("S", "c")["num_ack_pending"], 4, "{retention}");
    }
}

#[test]
fn messages_of_a_deleted_consumer_are_removed_once_the_disk_allows_it() {
    for other in [false, true] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s", "o"], "retention": "interest"}),
        );
        durable(&mut t, "S", "c", json!({"filter_subject": "s"}));
        if other {
            durable(&mut t, "S", "other", json!({"filter_subject": "o"}));
        }
        t.store("S").set_segment_size(1);
        for i in 1..=3 {
            t.publish("s", None, &i.to_string());
        }
        // Nor can the start of the stream be moved
        let refused = t.store("S").refuse_deletes();
        let deleted = t.request("CONSUMER.DELETE.S.c", Value::Null);
        assert_eq!(deleted["success"], true, "{deleted}");
        assert_eq!(t.messages("S"), 3, "{other}");
        drop(refused);
        t.engine.tick();
        assert_eq!(t.messages("S"), 0, "{other}");
    }
}

/// The purge fails, a consumer may come, and then there is a tick
#[test]
fn a_failed_purge_is_made_up_for_without_looking_at_each_sequence() {
    for other in [false, true] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s"], "retention": "interest"}),
        );
        durable(&mut t, "S", "c", json!({}));
        t.store("S").set_segment_size(2_000);
        for i in 1..=1800 {
            t.publish("s", None, &i.to_string());
        }
        // Far more sequences than messages
        t.store("S").skip_to(1 << 60).unwrap();
        t.publish("s", None, "last");
        t.store("S").sync().unwrap();
        // Neither the purge works nor the delete records
        t.store("S").set_segment_size(1);
        let refused = t.store("S").refuse_deletes();
        let first = t.file("S/msgs/00000000000000000001.seg");
        let away = t.file("S/away");
        std::fs::rename(&first, &away).unwrap();
        let before = t.store("S").loads;
        t.request("CONSUMER.DELETE.S.c", Value::Null);
        // The info would read the first message, and keep its index in memory
        assert_eq!(t.store("S").state().msgs, 1801);
        drop(refused);
        if other {
            durable(&mut t, "S", "other", json!({"deliver_policy": "new"}));
        }
        t.engine.tick();
        let loads = t.store("S").loads - before;
        assert!(loads < 40, "{other}: read {loads} times");
        // Those that could not be read
        let left = t.store("S").state().msgs;
        assert!((1..200).contains(&left), "{left}");
        std::fs::rename(&away, &first).unwrap();
    }
}

#[test]
fn a_deleted_consumer_makes_room_although_the_disk_is_full() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s"], "retention": "interest"}),
    );
    durable(&mut t, "S", "c", json!({}));
    t.store("S").set_segment_size(2_000);
    for i in 1..=1800 {
        t.publish("s", None, &i.to_string());
    }
    let files = |t: &TestEngine| t.file("S/msgs").read_dir_utf8().unwrap().count();
    let before = files(&t);
    // No room for the file that a purge writes first, and it stays so
    std::fs::create_dir(t.file("S/msgs/head.json")).unwrap();
    t.request("CONSUMER.DELETE.S.c", Value::Null);
    // Before the next tick, as after a restart nobody would know of them
    assert_eq!(t.store("S").state().msgs, 0);
    let _ = t.store("S").sync();
    t.engine.tick();
    assert!(files(&t) < before / 2, "{} of {before}", files(&t));
}

/// As above, but another consumer stays, so that the stream is not purged
#[test]
fn a_deleted_consumer_makes_room_although_no_segment_can_be_started() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s", "o"], "retention": "interest"}),
    );
    durable(&mut t, "S", "c", json!({"filter_subject": "s"}));
    durable(&mut t, "S", "other", json!({"filter_subject": "o"}));
    t.store("S").set_segment_size(1);
    for i in 1..=3 {
        t.publish("s", None, &i.to_string());
    }
    let _full = t.store("S").refuse_new_files();
    t.request("CONSUMER.DELETE.S.c", Value::Null);
    assert_eq!(t.messages("S"), 0);
    assert!(!t.file(&format!("S/{FIRST_SEGMENT}")).exists());
}

#[test]
fn a_segment_that_cannot_be_read_is_tried_once_when_a_consumer_is_deleted() {
    for other in [false, true] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s", "o"], "retention": "interest"}),
        );
        durable(&mut t, "S", "c", json!({"filter_subject": "s"}));
        if other {
            durable(&mut t, "S", "other", json!({"filter_subject": "o"}));
        }
        t.store("S").set_segment_size(2_000);
        // More segments than it keeps the indexes of
        for i in 1..=1800 {
            t.publish("s", None, &i.to_string());
        }
        t.restart();
        let first = t.file("S/msgs/00000000000000000001.seg");
        let segments = t.file("S/msgs").read_dir_utf8().unwrap().count();
        assert!((10..20).contains(&segments), "{segments}");
        let away = t.file("S/away");
        std::fs::rename(&first, &away).unwrap();
        let before = t.store("S").loads;
        t.request("CONSUMER.DELETE.S.c", Value::Null);
        let loads = t.store("S").loads - before;
        assert!(loads <= segments, "{other}: read {loads} times");
        // Those in the other segments are gone
        let left = t.store("S").state().msgs;
        assert!(left < 200, "{other}: {left}");
        assert_eq!(left > 0, other);
        std::fs::rename(&away, &first).unwrap();
        t.restart();
        assert_eq!(t.messages("S"), 0, "{other}");
    }
}

#[test]
fn a_message_that_cannot_be_read_does_not_keep_those_of_a_deleted_consumer() {
    for other in [false, true] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s", "o"], "retention": "interest"}),
        );
        durable(&mut t, "S", "c", json!({"filter_subject": "s"}));
        if other {
            durable(&mut t, "S", "other", json!({"filter_subject": "o"}));
        }
        t.store("S").set_segment_size(1);
        for i in 1..=6 {
            t.publish("s", None, &i.to_string());
        }
        t.restart();
        let first = t.file("S/msgs/00000000000000000001.seg");
        let away = t.file("S/away");
        std::fs::rename(&first, &away).unwrap();
        let deleted = t.request("CONSUMER.DELETE.S.c", Value::Null);
        assert_eq!(deleted["success"], true, "{deleted}");
        std::fs::rename(&away, &first).unwrap();
        // With another consumer nobody can tell whether it needs the first one
        assert_eq!(t.messages("S"), u64::from(other));
        t.restart();
        t.engine.tick();
        assert_eq!(t.messages("S"), 0);
    }
}

#[test]
fn an_interest_stream_keeps_what_was_given_up_until_somebody_takes_it() {
    for ack_policy in ["explicit", "all"] {
        let mut t = TestEngine::new();
        stream(
            &mut t,
            json!({"name": "S", "subjects": ["s"], "retention": "interest"}),
        );
        let config = json!({"ack_policy": ack_policy, "ack_wait": 5_000_000, "max_deliver": 1});
        durable(&mut t, "S", "c", config);
        for i in 1..=5 {
            t.publish("s", None, &i.to_string());
        }
        let got = t.fetch("S", "c", 5);
        t.run_for(Duration::from_millis(20));
        assert_eq!(t.consumer("S", "c")["num_ack_pending"], 0);
        t.restart();
        assert_eq!(t.messages("S"), 5, "{ack_policy}: after a restart");
        t.engine.tick();
        t.crash_and(|_| {});
        assert_eq!(t.messages("S"), 5, "{ack_policy}: after a crash");
        assert!(t.fetch("S", "c", 5).is_empty());

        // An ack may still come, late as it is
        t.send(&got[3].1, None, None, "+ACK");
        let left = if ack_policy == "all" { 1 } else { 4 };
        assert_eq!(t.messages("S"), left, "{ack_policy}: after a late ack");
        t.restart();
        assert_eq!(t.messages("S"), left, "{ack_policy}: after that");
        t.request("STREAM.PURGE.S", Value::Null);
        assert_eq!(t.messages("S"), 0);
        let given_up = &t.engine.streams["S"].consumers["c"].given_up();
        assert!(given_up.is_empty(), "{given_up:?}");
    }
}

/// Publishes messages of which every second one is acknowledged, and gives up
/// the others; returns the acks of those
fn give_up_every_second(t: &mut TestEngine, limits: Value, msgs: usize) -> Vec<String> {
    let mut config = json!({"name": "S", "subjects": ["s"]});
    for (key, value) in limits.as_object().unwrap() {
        config[key] = value.clone();
    }
    stream(t, config);
    let config = json!({"ack_wait": 1_000_000, "max_deliver": 1, "max_ack_pending": 10_000});
    durable(t, "S", "c", config);
    for i in 0..msgs {
        t.publish("s", None, &i.to_string());
    }
    let mut late = Vec::new();
    for (i, (_, ack)) in t.fetch("S", "c", msgs as u64).into_iter().enumerate() {
        match i % 2 {
            0 => t.send(&ack, None, None, "+ACK"),
            _ => late.push(ack),
        }
    }
    t.run_for(Duration::from_millis(20));
    late
}

fn given_up(t: &TestEngine) -> Vec<(u64, u64)> {
    t.engine.streams["S"].consumers["c"].given_up()
}

#[test]
fn what_was_given_up_takes_little_room() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    give_up_every_second(&mut t, json!({"retention": "interest"}), 2200);
    assert_eq!(given_up(&t).len(), 1000);
    assert_eq!(given_up(&t).last(), Some(&(2200, 2200)));
    t.restart();
    // None is lost
    assert!(t.messages("S") >= 1100);
}

#[test]
fn what_was_given_up_is_forgotten_when_the_limits_remove_it() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    let limits = json!({"retention": "interest", "max_msgs": 100});
    give_up_every_second(&mut t, limits, 100);
    assert_eq!(given_up(&t).len(), 50);
    for i in 0..95 {
        t.publish("s", None, &i.to_string());
    }
    let first = t.store("S").state().first_seq;
    assert!(given_up(&t)[0].0 >= first, "{:?}, {first}", given_up(&t));
    assert_eq!(given_up(&t).len(), 5);
}

#[test]
fn what_was_given_up_is_not_kept_where_nobody_asks_for_it() {
    for retention in ["limits", "workqueue"] {
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
        let late = give_up_every_second(&mut t, json!({"retention": retention}), 100);
        assert!(given_up(&t).is_empty(), "{retention}");
        // A late ack still counts
        let before = t.messages("S");
        t.send(&late[0], None, None, "+ACK");
        let removed = u64::from(retention == "workqueue");
        assert_eq!(t.messages("S"), before - removed, "{retention}");
    }
}

#[test]
fn late_acks_do_not_take_more_room_and_remove_their_messages() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s"], "retention": "interest"}),
    );
    let config = json!({"ack_wait": 1_000_000, "max_deliver": 1, "max_ack_pending": 10_000});
    durable(&mut t, "S", "c", config);
    for i in 0..2400 {
        t.publish("s", None, &i.to_string());
    }
    let acks = t.fetch("S", "c", 2400);
    t.run_for(Duration::from_millis(20));
    assert_eq!(given_up(&t), [(1, 2400)]);
    for (_, ack) in acks.iter().step_by(2) {
        t.send(ack, None, None, "+ACK");
    }
    assert_eq!(t.messages("S"), 1200);
    t.engine.tick();
    assert!(given_up(&t).len() <= 1000);
    assert_eq!(t.messages("S"), 1200);
}

#[test]
fn an_ack_is_confirmed_only_once_it_is_saved() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.publish("s", None, "1");
    let got = t.fetch("S", "c", 1);
    // A file where the directory is to be: nothing can be saved in it
    let dir = t.file("S/consumers");
    std::fs::rename(&dir, t.file("S/aside")).unwrap();
    std::fs::write(&dir, "").unwrap();
    t.send(&got[0].1, Some("confirm"), None, "+ACK");
    assert!(replies_to(&t.take(), "confirm").is_empty());

    std::fs::remove_file(&dir).unwrap();
    std::fs::rename(t.file("S/aside"), &dir).unwrap();
    t.send(&got[0].1, Some("confirm"), None, "+ACK");
    assert_eq!(replies_to(&t.take(), "confirm").len(), 1);
    t.crash();
    assert_eq!(t.consumer("S", "c")["num_ack_pending"], 0);
    assert_eq!(t.consumer("S", "c")["ack_floor"]["stream_seq"], 1);
}

#[test]
fn a_failing_part_of_the_periodic_work_does_not_stop_the_rest() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.listen("out");
    durable(
        &mut t,
        "S",
        "p",
        json!({"deliver_subject": "out", "idle_heartbeat": 100_000_000, "ack_policy": "none"}),
    );
    t.publish("s", None, "1");
    t.fetch("S", "c", 1);
    let dir = t.file("S/consumers");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    t.engine.last_save = Instant::now().checked_sub(MIN_SAVE_INTERVAL).unwrap();
    t.take();
    t.run_for(Duration::from_millis(150));
    let errors = &mut t.engine.streams.get_mut("S").unwrap().errors;
    assert!(errors.save.worked(), "the save did not fail");
    let heartbeats = replies_to(&t.take(), "out");
    assert!(!heartbeats.is_empty());
}

// --- Damage

#[test]
fn a_damaged_message_is_skipped_and_later_ones_are_stored_once() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    for name in ["a", "z"] {
        durable(&mut t, "S", name, json!({}));
    }
    for i in 1..=3 {
        t.publish("s", None, &format!("m{i}"));
    }
    let segment = t.file("S").join(FIRST_SEGMENT);
    let mut data = std::fs::read(&segment).unwrap();
    data[12] ^= 0xff;
    std::fs::write(&segment, data).unwrap();
    for name in ["a", "z"] {
        let got = pull(&mut t, "S", name, json!({"batch": 10}));
        assert_eq!(got, vec!["m2", "m3"], "consumer {name}");
    }
    t.take();
    let id = msg_id("m-1");
    assert_eq!(t.publish("s", Some(&id), "m4")["seq"], 4);
    assert_eq!(t.publish("s", Some(&id), "m4")["duplicate"], true);
}

// --- The power fails

#[test]
fn a_consumer_delivers_messages_that_reuse_sequences_lost_in_a_power_cut() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.publish("s", None, "m1");
    let segment = t.file("S").join(FIRST_SEGMENT);
    let synced = std::fs::read(&segment).unwrap();
    for i in 2..=10 {
        t.publish("s", None, &format!("m{i}"));
    }
    for (_, ack) in t.fetch("S", "c", 100) {
        t.send(&ack, Some("confirm"), None, "+ACK");
    }
    // The consumer's file survives, the messages 2 to 10 do not
    t.crash_and(|_| std::fs::write(&segment, synced).unwrap());
    assert_eq!(t.messages("S"), 1);
    t.publish("s", None, "new2");
    // Also after another crash
    t.crash();
    t.publish("s", None, "new3");
    assert_eq!(payloads(&t.fetch("S", "c", 100)), vec!["new2", "new3"]);
}

/// A directory in the place of the temporary file: the consumer cannot be saved, as
/// on a full disk
fn refuse_to_save(dir: &Utf8Path, stream: &str, consumer: &str) -> Utf8PathBuf {
    let blocked = dir.join(format!("{stream}/consumers/.{consumer}.json.tmp"));
    std::fs::create_dir(&blocked).unwrap();
    blocked
}

#[test]
fn a_stream_opens_although_the_disk_is_full() {
    for retention in ["limits", "workqueue", "interest"] {
        let mut t = TestEngine::new();
        let config = json!({"name": "S", "subjects": ["s"], "retention": retention, "max_msgs": 3});
        stream(&mut t, config);
        durable(&mut t, "S", "c", json!({}));
        // The limits remove messages that the saved consumer has yet to deliver
        for i in 1..=10 {
            t.publish("s", None, &i.to_string());
        }
        t.crash_and(|dir| drop(refuse_to_save(dir, "S", "c")));
        let got = t.fetch("S", "c", 10);
        assert_eq!(payloads(&got), ["8", "9", "10"], "{retention}");
        // A consumer that is behind on the disk catches up at each start
        assert_eq!(t.publish("s", None, "11")["seq"], 11, "{retention}");
        for (_, ack) in &got {
            t.send(ack, None, None, "+ACK");
        }
        let left = if retention == "limits" { 3 } else { 1 };
        assert_eq!(t.messages("S"), left, "{retention}");
        t.crash();
        let got = t.fetch("S", "c", 10);
        assert_eq!(payloads(&got).last(), Some(&"11"), "{retention}");
    }
}

/// Stream S keeps its first message and loses the others in a power cut, while
/// what its consumer saved counts them as delivered, and cannot be replaced
fn lose_messages_that_a_consumer_has_delivered(t: &mut TestEngine) -> Utf8PathBuf {
    durable(t, "S", "c", json!({}));
    lose_messages_that_are_delivered(t)
}

/// The same for a consumer c that exists
fn lose_messages_that_are_delivered(t: &mut TestEngine) -> Utf8PathBuf {
    t.publish("s", None, "m1");
    t.engine.sync_sources();
    t.store("S").flush().unwrap();
    let segment = t.file("S").join(FIRST_SEGMENT);
    let synced = std::fs::read(&segment).unwrap();
    for i in 2..=10 {
        t.publish("s", None, &format!("m{i}"));
    }
    let got = t.fetch("S", "c", 100);
    assert_eq!(got.len(), 10);
    for (_, ack) in &got[1..] {
        t.send(ack, Some("confirm"), None, "+ACK");
    }
    let mut blocked = Utf8PathBuf::new();
    t.crash_and(|dir| {
        std::fs::write(&segment, synced).unwrap();
        blocked = refuse_to_save(dir, "S", "c");
    });
    blocked
}

#[test]
fn a_stream_that_lost_messages_takes_new_ones_only_once_its_consumers_are_saved() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    let blocked = lose_messages_that_a_consumer_has_delivered(&mut t);
    // Also if it is killed again meanwhile
    for _ in 0..2 {
        assert_eq!(t.messages("S"), 1);
        t.engine.tick();
        let refused = t.publish("s", None, "new2");
        assert_eq!(refused["error"]["code"], 503, "{refused}");
        assert_eq!(error_code(&refused), 10077);
        assert_eq!(t.messages("S"), 1);
        t.crash();
    }
    // What is there can be acknowledged and deleted
    assert_eq!(t.consumer("S", "c")["num_ack_pending"], 1);
    let deleted = t.request("STREAM.MSG.DELETE.S", json!({"seq": 1}));
    assert_eq!(deleted["success"], true, "{deleted}");
    assert_eq!(t.consumer("S", "c")["num_ack_pending"], 0);

    // Once there is room, it goes on by itself
    std::fs::remove_dir(&blocked).unwrap();
    t.engine.tick();
    assert_eq!(t.publish("s", None, "new2")["seq"], 2);
    t.crash();
    assert_eq!(t.publish("s", None, "new3")["seq"], 3);
    assert_eq!(payloads(&t.fetch("S", "c", 100)), ["new2", "new3"]);
}

#[test]
fn a_mirror_that_lost_messages_takes_them_again_once_its_consumers_are_saved() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "O", "subjects": ["s"]}));
    stream(&mut t, json!({"name": "S", "mirror": {"name": "O"}}));
    let blocked = lose_messages_that_a_consumer_has_delivered(&mut t);
    t.engine.commit();
    assert_eq!(t.messages("O"), 10);
    assert_eq!(t.messages("S"), 1);
    std::fs::remove_dir(&blocked).unwrap();
    t.engine.tick();
    t.engine.commit();
    assert_eq!(t.messages("S"), 10);
    t.crash();
    let again: Vec<String> = (2..=10).map(|i| format!("m{i}")).collect();
    assert_eq!(payloads(&t.fetch("S", "c", 100)), again);
}

#[test]
fn a_stream_takes_messages_once_the_consumer_that_cannot_be_saved_is_deleted() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    lose_messages_that_a_consumer_has_delivered(&mut t);
    // Its file would come back at the next start, and count new messages as delivered
    let (file, aside) = (t.file("S/consumers/c.json"), t.file("S/aside"));
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    let failed = t.request("CONSUMER.DELETE.S.c", Value::Null);
    assert!(failed["error"].is_object(), "{failed}");
    assert_eq!(t.publish("s", None, "new2")["error"]["code"], 503);

    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    let deleted = t.request("CONSUMER.DELETE.S.c", Value::Null);
    assert_eq!(deleted["success"], true, "{deleted}");
    assert_eq!(t.publish("s", None, "new2")["seq"], 2);
}

/// After a power cut the removed file could be back, once the stream has new messages
#[cfg(unix)]
#[test]
fn a_stream_takes_messages_only_once_the_removal_of_its_consumer_is_synced() {
    use std::os::unix::fs::PermissionsExt;
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    lose_messages_that_a_consumer_has_delivered(&mut t);
    let dir = t.file("S/consumers");
    // Files in it can be removed, but it cannot be opened, so not be synced
    let set_mode = |mode| {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o300);
    let as_root = std::fs::File::open(&dir).is_ok();
    if !as_root {
        // Also the second time, when the file is gone already
        for _ in 0..2 {
            let failed = t.request("CONSUMER.DELETE.S.c", Value::Null);
            assert!(failed["error"].is_object(), "{failed}");
            assert!(!t.file("S/consumers/c.json").exists());
            assert_eq!(t.publish("s", None, "new2")["error"]["code"], 503);
        }
    }
    set_mode(0o700);
    let deleted = t.request("CONSUMER.DELETE.S.c", Value::Null);
    assert_eq!(deleted["success"], true, "{deleted}");
    assert_eq!(t.publish("s", None, "new2")["seq"], 2);
}

#[test]
fn a_consumer_that_cannot_be_saved_does_not_hold_up_the_others() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    for name in ["a", "z"] {
        durable(&mut t, "S", name, json!({}));
    }
    let blocked = lose_messages_that_a_consumer_has_delivered(&mut t);
    for name in ["a", "z"] {
        // As if they had delivered all of it as well
        let saved = std::fs::read_to_string(t.file("S/consumers/c.json")).unwrap();
        let saved = saved.replace(
            "\"durable_name\":\"c\"",
            &format!("\"durable_name\":\"{name}\""),
        );
        let saved = saved.replace("\"name\":\"c\"", &format!("\"name\":\"{name}\""));
        std::fs::write(t.file(&format!("S/consumers/{name}.json")), saved).unwrap();
    }
    t.crash_and(|dir| {
        for name in ["a", "z"] {
            refuse_to_save(dir, "S", name);
        }
        std::fs::remove_dir(&blocked).unwrap();
    });
    let ahead = |t: &TestEngine| -> Vec<String> {
        let consumers = t.engine.streams["S"].consumers.values();
        let ahead = consumers.filter(|c| c.is_ahead_on_disk());
        ahead.map(|c| c.name.clone()).collect()
    };
    assert_eq!(ahead(&t), ["a", "z"]);
    std::fs::remove_dir(t.file("S/consumers/.z.json.tmp")).unwrap();
    t.engine.tick();
    assert_eq!(ahead(&t), ["a"]);
    let errors = &mut t.engine.streams.get_mut("S").unwrap().errors;
    assert!(errors.save.worked(), "the log says that it works again");
}

/// Whichever is looked at first when the stream is opened
#[test]
fn a_start_does_not_say_that_consumers_are_saved_while_one_is_not() {
    for blocked in ["a", "z"] {
        let mut t = TestEngine::new();
        stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
        for name in ["a", "z"] {
            durable(&mut t, "S", name, json!({}));
        }
        t.publish("s", None, "m1");
        let segment = t.file("S").join(FIRST_SEGMENT);
        let synced = std::fs::read(&segment).unwrap();
        t.publish("s", None, "m2");
        for name in ["a", "z"] {
            for (_, ack) in t.fetch("S", name, 2) {
                t.send(&ack, Some("confirm"), None, "+ACK");
            }
        }
        t.crash_and(|dir| {
            std::fs::write(&segment, synced).unwrap();
            refuse_to_save(dir, "S", blocked);
        });
        let stream = t.engine.streams.get_mut("S").unwrap();
        let ahead = stream.consumers.values().filter(|c| c.is_ahead_on_disk());
        assert_eq!(ahead.map(|c| &c.name).collect::<Vec<_>>(), [blocked]);
        assert!(stream.errors.save.worked(), "{blocked}: not failing");
    }
}

#[test]
fn an_inactive_consumer_that_cannot_be_deleted_is_logged_once() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({"inactive_threshold": 50_000_000}));
    lose_messages_that_are_delivered(&mut t);
    let file = t.file("S/consumers/c.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    t.run_for(Duration::from_millis(100));
    let stream = t.engine.streams.get_mut("S").unwrap();
    assert_eq!(stream.consumers.len(), 1);
    assert!(!stream.errors.delete.failed(), "not logged");
    std::fs::remove_dir(&file).unwrap();
    t.engine.tick();
    let stream = t.engine.streams.get_mut("S").unwrap();
    assert_eq!(stream.consumers.len(), 0);
    assert!(!stream.errors.delete.worked(), "still failing");
    assert_eq!(t.publish("s", None, "new2")["seq"], 2);
}

/// It is never saved while the broker runs
#[test]
fn an_ephemeral_consumer_does_not_keep_a_stream_from_taking_messages() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    let config = json!({"name": "e", "ack_policy": "explicit",
                        "inactive_threshold": 600_000_000_000_i64});
    let created = t.request(
        "CONSUMER.CREATE.S.e",
        json!({"stream_name": "S", "config": config}),
    );
    assert!(created.get("error").is_none(), "{created}");
    t.publish("s", None, "m1");
    let segment = t.file("S").join(FIRST_SEGMENT);
    let synced = std::fs::read(&segment).unwrap();
    t.publish("s", None, "m2");
    assert_eq!(t.fetch("S", "e", 2).len(), 2);
    for stream in t.engine.streams.values_mut() {
        stream.flush().unwrap();
    }
    assert!(t.file("S/consumers/e.json").exists());
    t.crash_and(|_| std::fs::write(&segment, synced).unwrap());
    assert_eq!(t.publish("s", None, "new2")["seq"], 2);
    assert_eq!(payloads(&t.fetch("S", "e", 1)), ["new2"]);
}

#[test]
fn a_consumer_is_saved_only_once_the_removal_of_its_messages_is_synced() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(3600));
    let syncer = t.engine.syncer.take();
    stream(
        &mut t,
        json!({"name": "W", "subjects": ["w"], "retention": "workqueue"}),
    );
    durable(&mut t, "W", "c", json!({}));
    for i in 1..=5 {
        t.publish("w", None, &i.to_string());
    }
    for (_, ack) in t.fetch("W", "c", 3) {
        t.send(&ack, None, None, "+ACK");
    }
    let file = t.file("W/consumers/c.json");
    let saved = std::fs::read(&file).unwrap();
    let stream = t.engine.streams.get_mut("W").unwrap();
    stream.set_consumers_aside();
    stream.tick(t.router.as_ref(), false);
    assert_eq!(std::fs::read(&file).unwrap(), saved, "saved too early");
    stream.store.sync().unwrap();
    stream.tick(t.router.as_ref(), false);
    assert_ne!(std::fs::read(&file).unwrap(), saved);
    drop(syncer);
    t.crash();
    assert_eq!(payloads(&t.fetch("W", "c", 10)), vec!["4", "5"]);
}

#[test]
fn consumer_progress_is_saved_no_more_often_than_the_streams_are_synced() {
    let mut t = TestEngine::with_sync_interval(Duration::from_secs(60));
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    let file = t.file("S/consumers/c.json");
    let before = std::fs::read(&file).unwrap();
    t.publish("s", None, "1");
    t.fetch("S", "c", 1);
    t.engine.last_save = Instant::now().checked_sub(Duration::from_secs(30)).unwrap();
    t.engine.tick();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    t.engine.last_save = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
    t.engine.tick();
    t.run_for(Duration::from_millis(20));
    let after = std::fs::read(&file).unwrap();
    assert_ne!(after, before);
    // Nothing changed since: the file is not written again
    std::fs::remove_file(&file).unwrap();
    t.engine.last_save = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
    t.run_for(Duration::from_millis(20));
    assert!(!file.exists());
}

// --- Restarts

#[test]
fn messages_in_flight_keep_their_ack_wait_over_a_restart() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({"ack_wait": 400_000_000}));
    t.publish("s", None, "1");
    let first = t.fetch("S", "c", 1);
    t.restart();
    assert!(t.fetch("S", "c", 1).is_empty());
    std::thread::sleep(Duration::from_millis(410));
    assert_eq!(t.fetch("S", "c", 1).len(), 1);
    // The consumer sequence of the first delivery is known still
    t.send(&first[0].1, None, None, "+ACK");
    assert_eq!(t.consumer("S", "c")["num_ack_pending"], 0);
}

#[test]
fn a_damaged_delivery_count_does_not_stop_the_broker() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({"ack_wait": 20_000_000}));
    for i in 1..=2 {
        t.publish("s", None, &i.to_string());
    }
    t.fetch("S", "c", 2);
    t.restart();
    t.crash_and(|dir| {
        let file = dir.join("S/consumers/c.json");
        let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["state"]["pending"], json!({"1": 1, "2": 1}));
        saved["state"]["pending"]["1"] = json!(u32::MAX);
        std::fs::write(&file, saved.to_string()).unwrap();
    });
    // More than once: the count is written back in between
    for _ in 0..2 {
        t.run_for(Duration::from_millis(30));
        assert_eq!(payloads(&t.fetch("S", "c", 2)), vec!["1", "2"]);
        t.restart();
    }
}

#[test]
fn an_ephemeral_consumer_goes_on_after_a_clean_restart_but_not_after_a_crash() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    let create = |t: &mut TestEngine, name: &str, memory: bool| {
        let config = json!({"name": name, "ack_policy": "explicit", "mem_storage": memory,
                            "inactive_threshold": 600_000_000_000_i64});
        let created = t.request(
            &format!("CONSUMER.CREATE.S.{name}"),
            json!({"stream_name": "S", "config": config}),
        );
        assert!(created.get("error").is_none(), "{created}");
    };
    create(&mut t, "e", false);
    create(&mut t, "m", true);
    // It costs no writes while the broker runs
    assert!(!t.file("S/consumers/e.json").exists());
    t.publish("s", None, "1");
    t.publish("s", None, "2");
    let got = t.fetch("S", "e", 1);
    t.send(&got[0].1, None, None, "+ACK");

    t.restart();
    assert_eq!(payloads(&t.fetch("S", "e", 10)), vec!["2"]);
    assert_eq!(error_code(&t.consumer("S", "m")), 10014);
    t.crash();
    assert_eq!(error_code(&t.consumer("S", "e")), 10014);
}

#[test]
fn an_interest_stream_drops_what_was_kept_for_an_ephemeral_consumer_lost_in_a_crash() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "I", "subjects": ["i.*"], "retention": "interest"}),
    );
    durable(&mut t, "I", "d", json!({"filter_subject": "i.d"}));
    t.request(
        "CONSUMER.CREATE.I.e",
        json!({"stream_name": "I", "config": {"name": "e", "ack_policy": "explicit",
               "filter_subject": "i.e", "inactive_threshold": 600_000_000_000_i64}}),
    );
    t.publish("i.e", None, "1");
    t.publish("i.d", None, "2");
    assert_eq!(t.messages("I"), 2);
    t.crash();
    assert_eq!(t.messages("I"), 1);
}

// --- Consumers

#[test]
fn a_push_consumer_without_heartbeats_stays_while_someone_listens() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    t.listen("out");
    let created = t.request(
        "CONSUMER.CREATE.S",
        json!({"stream_name": "S", "config": {"deliver_subject": "out", "ack_policy": "none",
               "inactive_threshold": 50_000_000}}),
    );
    let name = created["name"].as_str().unwrap().to_string();
    t.run_for(Duration::from_millis(150));
    t.take();
    t.send("s", None, None, "1");
    assert_eq!(replies_to(&t.take(), "out"), vec!["1"]);

    t.router.interest.lock().unwrap().clear();
    t.run_for(Duration::from_millis(100));
    assert_eq!(error_code(&t.consumer("S", &name)), 10014);
}

#[test]
fn a_durable_consumer_goes_after_its_inactive_threshold() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "I", "subjects": ["i"], "retention": "interest"}),
    );
    durable(
        &mut t,
        "I",
        "gone",
        json!({"inactive_threshold": 50_000_000}),
    );
    durable(&mut t, "I", "stays", json!({}));
    t.publish("i", None, "1");
    let got = t.fetch("I", "stays", 1);
    t.send(&got[0].1, None, None, "+ACK");
    assert_eq!(t.messages("I"), 1);
    t.run_for(Duration::from_millis(100));
    assert_eq!(error_code(&t.consumer("I", "gone")), 10014);
    assert!(!t.file("I/consumers/gone.json").exists());
    assert_eq!(t.messages("I"), 0);
    assert!(t.consumer("I", "stays").get("error").is_none());
}

#[test]
fn delivering_many_unacknowledged_messages_again_takes_time_in_proportion() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(
        &mut t,
        "S",
        "c",
        json!({"ack_wait": 300_000_000, "max_ack_pending": -1}),
    );
    let n = 20_000;
    for _ in 0..n {
        t.engine.handle(Message {
            subject: Bytes::from_static(b"s"),
            reply: None,
            headers: None,
            payload: Bytes::from_static(b"x"),
        });
    }
    t.engine.commit();
    let started = Instant::now();
    assert_eq!(t.fetch("S", "c", n).len() as u64, n);
    let first = started.elapsed();
    std::thread::sleep(Duration::from_millis(310));
    let started = Instant::now();
    assert_eq!(t.fetch("S", "c", n).len() as u64, n);
    let again = started.elapsed();
    // It was a thousand times longer
    assert!(
        again < 10 * first + Duration::from_millis(500),
        "{first:?}, then {again:?}"
    );
}

#[test]
fn a_pause_that_ended_long_ago_is_no_pause() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    let reply = t.request(
        "CONSUMER.PAUSE.S.c",
        json!({"pause_until": "1700-01-01T00:00:00Z"}),
    );
    assert_eq!(reply["paused"], false, "{reply}");
}

#[test]
fn updating_a_consumer_does_not_resume_it() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.request(
        "CONSUMER.PAUSE.S.c",
        json!({"pause_until": "2099-01-01T00:00:00Z"}),
    );
    let updated = durable(&mut t, "S", "c", json!({"description": "changed"}));
    assert_eq!(updated["paused"], true, "{updated}");
}

#[test]
fn creating_a_consumer_again_returns_it_if_it_is_the_same() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    let create = |t: &mut TestEngine, action: &str, max: i64| {
        t.request(
            "CONSUMER.CREATE.S.c",
            json!({"stream_name": "S", "action": action, "config":
                   {"durable_name": "c", "ack_policy": "explicit", "max_deliver": max}}),
        )
    };
    let missing = create(&mut t, "update", 3);
    assert_eq!(error_code(&missing), 10149);
    let first = create(&mut t, "create", 3);
    t.publish("s", None, "1");
    t.fetch("S", "c", 1);
    let again = create(&mut t, "create", 3);
    assert_eq!(again["created"], first["created"], "{again}");
    assert_eq!(again["num_ack_pending"], 1);
    assert_eq!(error_code(&create(&mut t, "create", 4)), 10148);
    assert_eq!(create(&mut t, "update", 4)["config"]["max_deliver"], 4);
    // Unless something changes, no file is written
    let file = t.file("S/consumers/c.json");
    std::fs::remove_file(&file).unwrap();
    t.engine
        .streams
        .get_mut("S")
        .unwrap()
        .consumers
        .get_mut("c")
        .unwrap()
        .save_set_aside(&t.config.store_dir)
        .unwrap();
    create(&mut t, "create", 4);
    assert!(!file.exists());
}

#[test]
fn a_consumer_that_delivers_into_its_own_stream_is_refused() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s.>"]}));
    let reply = create_consumer(
        &mut t,
        "S",
        json!({"durable_name": "c", "deliver_subject": "s.out", "ack_policy": "none"}),
    );
    assert_eq!(error_code(&reply), 10081, "{reply}");
}

#[test]
fn a_consumer_cannot_deliver_to_the_subjects_of_the_broker() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    let config = |to: &str| json!({"durable_name": "c", "deliver_subject": to});
    let reply = create_consumer(&mut t, "S", config("$MQTT.ack.1.1"));
    assert_eq!(error_code(&reply), 10112, "{reply}");
    // Nor by an update
    durable(&mut t, "S", "c", config("out"));
    let reply = create_consumer(&mut t, "S", config("$MQTT.ack.1.1"));
    assert_eq!(error_code(&reply), 10112, "{reply}");
}

#[test]
fn a_late_ack_removes_the_message_from_a_work_queue() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "W", "subjects": ["w"], "retention": "workqueue"}),
    );
    durable(
        &mut t,
        "W",
        "c",
        json!({"ack_wait": 20_000_000, "max_deliver": 1}),
    );
    t.publish("w", None, "1");
    t.publish("w", None, "2");
    let got = t.fetch("W", "c", 1);
    std::thread::sleep(Duration::from_millis(30));
    // Its only delivery is over
    assert_eq!(payloads(&t.fetch("W", "c", 1)), vec!["2"]);
    t.send(&got[0].1, None, None, "+ACK");
    assert_eq!(t.messages("W"), 1);
    // Not one that was never delivered
    let never = got[0].1.replace(".1.1.1.", ".1.9.9.");
    t.publish("w", None, "3");
    t.send(&never, None, None, "+ACK");
    assert_eq!(t.messages("W"), 2);
}

#[test]
fn an_idle_consumer_does_not_walk_over_deleted_messages_again() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s.*"]}));
    durable(&mut t, "S", "c", json!({"filter_subject": "s.a"}));
    for _ in 0..10 {
        t.publish("s.b", None, "x");
    }
    assert!(t.fetch("S", "c", 1).is_empty());
    let c = &t.engine.streams["S"].consumers["c"];
    assert_eq!(c.watches().0, 11);
}

#[test]
fn a_no_wait_pull_with_an_expiry_ends_once_there_are_no_more_messages() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.publish("s", None, "1");
    let request = json!({"batch": 10, "no_wait": true, "expires": 5_000_000_000_i64});
    assert_eq!(
        pull(&mut t, "S", "c", request.clone()),
        vec!["1", "NATS/1.0 408 Request Timeout"]
    );
    // It waits for a first message
    assert!(pull(&mut t, "S", "c", request).is_empty());
    t.send("s", None, None, "2");
    assert_eq!(
        replies_to(&t.take(), "inbox"),
        vec!["2", "NATS/1.0 408 Request Timeout"]
    );
}

#[test]
fn an_ack_can_ask_for_the_next_message() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    for i in 1..=4 {
        t.publish("s", None, &i.to_string());
    }
    let got = t.fetch("S", "c", 1);
    t.take();
    t.send(&got[0].1, Some("next"), None, "+NXT");
    assert_eq!(replies_to(&t.take(), "next"), vec!["2"]);
    t.send(&got[0].1, Some("next"), None, "+NXT {\"batch\": 2}");
    assert_eq!(replies_to(&t.take(), "next"), vec!["3", "4"]);
    assert_eq!(t.consumer("S", "c")["ack_floor"]["stream_seq"], 1);
}

#[test]
fn only_an_ack_acknowledges() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.publish("s", None, "1");
    let ack = t.fetch("S", "c", 1)[0].1.clone();
    for payload in ["+ACKX", "bogus", "-NAK{\"delay\":60000000000}", "-NAK 60s"] {
        t.send(&ack, None, None, payload);
        assert_eq!(t.consumer("S", "c")["num_ack_pending"], 1, "{payload}");
        // Nor is it delivered again at once
        assert!(t.fetch("S", "c", 1).is_empty(), "{payload}");
    }
    t.send(&ack, None, None, "-NAK");
    assert_eq!(t.fetch("S", "c", 1).len(), 1);
}

#[test]
fn flow_control_goes_on_after_a_message_larger_than_the_window() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    t.listen("out");
    durable(
        &mut t,
        "S",
        "c",
        json!({"deliver_subject": "out", "flow_control": true, "idle_heartbeat": 1_000_000_000}),
    );
    t.take();
    let mut data = 0;
    let mut answered = 0;
    let mut answer = |t: &mut TestEngine| {
        let mut asked = None;
        for (to, msg) in t.take() {
            if to != "out" {
            } else if msg.payload.is_empty() {
                asked = msg.reply.or(asked);
            } else {
                data += 1;
            }
        }
        if let Some(reply) = &asked {
            answered += 1;
            t.send(std::str::from_utf8(reply).unwrap(), None, None, "");
        }
        (asked.is_some(), data)
    };
    for size in [1_100_000, 900_000, 3_300_000] {
        t.send("s", None, None, &"x".repeat(size));
    }
    for _ in 0..3 {
        t.send("s", None, None, "x");
    }
    while answer(&mut t).0 {}
    assert_eq!(answer(&mut t).1, 6);
}

#[test]
fn requests_that_cannot_be_served_are_told_so() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    let expires = json!({"expires": 60_000_000_000_i64});
    for (stream, consumer) in [("S", "none"), ("NONE", "c")] {
        let got = pull(&mut t, stream, consumer, expires.clone());
        assert_eq!(got, vec!["NATS/1.0 503"], "{stream} {consumer}");
        let ack = format!("$JS.ACK.{stream}.{consumer}.1.1.1.1.0");
        t.send(&ack, Some("confirm"), None, "");
        assert_eq!(replies_to(&t.take(), "confirm"), vec!["NATS/1.0 503"]);
    }
    let bad = pull(&mut t, "S", "c", json!({"batch": "x"}));
    assert!(bad[0].starts_with("NATS/1.0 400 Bad Request"), "{bad:?}");
    assert!(pull(&mut t, "S", "c", expires).is_empty());
    t.send("$JS.API.STREAM.DELETE.S", Some("reply"), None, "");
    assert_eq!(
        replies_to(&t.take(), "inbox"),
        vec!["NATS/1.0 409 Consumer Deleted"]
    );
}

// --- num_pending

#[test]
fn num_pending_counts_what_is_left_to_deliver() {
    let mut t = TestEngine::new();
    for (name, config) in [
        ("L", json!({"max_msgs": 10})),
        ("K", json!({"max_msgs_per_subject": 1})),
    ] {
        let mut config = config;
        config["name"] = json!(name);
        let prefix = name.to_lowercase();
        config["subjects"] = json!([format!("{prefix}.*")]);
        stream(&mut t, config);
        let filter = json!({"filter_subject": format!("{prefix}.a")});
        durable(&mut t, name, "filtered", filter);
        durable(&mut t, name, "all", json!({}));
        t.publish(&format!("{prefix}.b"), None, "x");
        for _ in 0..50 {
            t.publish(&format!("{prefix}.a"), None, "x");
        }
        let left = if name == "L" { (10, 10) } else { (1, 2) };
        assert_eq!(t.pending(name, "filtered"), left.0, "{name}");
        assert_eq!(t.pending(name, "all"), left.1, "{name}");
        for consumer in ["filtered", "all"] {
            let got = t.fetch(name, consumer, 100);
            // The last delivery says that there are no more
            assert!(got.last().unwrap().1.ends_with(".0"), "{got:?}");
            assert_eq!(t.pending(name, consumer), 0);
        }
    }
}

#[test]
fn num_pending_counts_a_rollup_once() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s.*"], "allow_rollup_hdrs": true}),
    );
    durable(&mut t, "S", "c", json!({"filter_subject": "s.*"}));
    t.publish("s.a", None, "x");
    for rollup in ["all", "sub"] {
        let headers = format!("NATS/1.0\r\nNats-Rollup: {rollup}\r\n\r\n");
        t.publish("s.a", Some(&headers), "x");
        assert_eq!(t.pending("S", "c"), 1, "{rollup}");
    }
}

/// Whatever happens to a stream, its consumers count the messages that they
/// have yet to deliver, and deliver each of them
#[test]
fn consumers_agree_with_their_stream_whatever_happens() {
    for seed in 0..60 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut t = TestEngine::with_sync_interval(Duration::from_secs(3600));
        let mut config = json!({"name": "S", "subjects": ["s.*"], "allow_rollup_hdrs": true});
        match seed % 4 {
            0 => config["max_msgs"] = json!(12),
            1 => config["max_msgs_per_subject"] = json!(3),
            2 => config["max_bytes"] = json!(700),
            _ => {}
        }
        stream(&mut t, config);
        let all = seed % 3 == 0;
        let policy = if all { "all" } else { "explicit" };
        let consumers = [
            ("every", None),
            ("some", Some("s.a")),
            ("wild", Some("s.*")),
        ];
        for (name, filter) in consumers {
            let mut config = json!({"ack_policy": policy, "ack_wait": 5_000_000,
                                    "max_ack_pending": 1 + rng.i64(0..20)});
            if let Some(filter) = filter {
                config["filter_subject"] = json!(filter);
            }
            durable(&mut t, "S", name, config);
        }
        let mut in_flight: Vec<(&str, String)> = Vec::new();
        let mut acked: HashSet<(&str, u64)> = HashSet::new();
        let seq_of = |ack: &str| -> u64 { ack.split('.').nth(5).unwrap().parse().unwrap() };
        for _ in 0..250 {
            match rng.u8(0..20) {
                0..=6 => {
                    let subject = ["s.a", "s.b", "s.c"][rng.usize(0..3)];
                    let rollup = match rng.u8(0..30) {
                        0 => Some("NATS/1.0\r\nNats-Rollup: all\r\n\r\n"),
                        1 => Some("NATS/1.0\r\nNats-Rollup: sub\r\n\r\n"),
                        _ => None,
                    };
                    t.publish(subject, rollup, "x");
                }
                7..=11 => {
                    let name = consumers[rng.usize(0..3)].0;
                    for (_, ack) in t.fetch("S", name, rng.u64(1..6)) {
                        let seq = seq_of(&ack);
                        assert!(!acked.contains(&(name, seq)), "seed {seed}: {name} {seq}");
                        in_flight.push((name, ack));
                    }
                }
                12..=14 if !in_flight.is_empty() => {
                    let (name, ack) = in_flight.swap_remove(rng.usize(0..in_flight.len()));
                    let pending = &t.engine.streams["S"].consumers[name].pending_acks();
                    let seq = seq_of(&ack);
                    acked.extend(
                        pending
                            .iter()
                            .filter(|s| if all { **s <= seq } else { **s == seq })
                            .map(|s| (name, *s)),
                    );
                    t.send(&ack, None, None, "+ACK");
                }
                15 if !in_flight.is_empty() => {
                    let (_, ack) = in_flight[rng.usize(0..in_flight.len())].clone();
                    t.send(&ack, None, None, ["-NAK", "+WPI"][rng.usize(0..2)]);
                }
                16 | 17 => {
                    let state = t.store("S").state();
                    if state.msgs > 0 {
                        let seq = rng.u64(state.first_seq..=state.last_seq);
                        t.request("STREAM.MSG.DELETE.S", json!({"seq": seq}));
                    }
                }
                18 => {
                    let request = match rng.u8(0..4) {
                        0 => json!({"filter": "s.a"}),
                        1 => json!({"keep": 3}),
                        2 => json!({"seq": t.store("S").state().last_seq}),
                        _ => json!({"filter": "s.b", "keep": 1}),
                    };
                    t.request("STREAM.PURGE.S", request);
                }
                _ => {
                    if rng.bool() {
                        t.restart();
                    } else {
                        std::thread::sleep(Duration::from_millis(6));
                        t.engine.tick();
                    }
                }
            }
            for (name, filter) in consumers {
                let next = t.engine.streams["S"].consumers[name].next_seq();
                let mut expected = 0;
                let mut seq = next;
                while let Some(msg) = t.store("S").next_from(seq).unwrap() {
                    seq = msg.seq + 1;
                    expected += u64::from(filter != Some("s.a") || &msg.subject[..] == b"s.a");
                }
                assert_eq!(t.pending("S", name), expected, "seed {seed}: {name}");
            }
        }
        // Everything left comes within a few ack waits
        for (name, filter) in consumers {
            let mut left = HashSet::new();
            let mut seq = 0;
            while let Some(msg) = t.store("S").next_from(seq + 1).unwrap() {
                seq = msg.seq;
                let wanted = filter != Some("s.a") || &msg.subject[..] == b"s.a";
                if wanted && !acked.contains(&(name, seq)) {
                    left.insert(seq);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while !left.is_empty() && Instant::now() < deadline {
                let got = t.fetch("S", name, 100);
                if got.is_empty() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                for (_, ack) in got {
                    let seq = seq_of(&ack);
                    left.retain(|s| if all { *s > seq } else { *s != seq });
                    t.send(&ack, None, None, "+ACK");
                }
            }
            let info = t.consumer("S", name);
            assert!(
                left.is_empty(),
                "seed {seed}: {name} never got {left:?}: {info}"
            );
            assert_eq!(t.consumer("S", name)["num_ack_pending"], 0, "seed {seed}");
        }
    }
}

// --- Streams

#[test]
fn a_no_ack_stream_does_not_reply() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s"], "no_ack": true}),
    );
    t.take();
    t.send("s", Some("inbox"), None, "a request");
    assert!(t.take().is_empty());
    assert_eq!(t.messages("S"), 1);
    // The broker's own MQTT front end has to know that it is stored
    t.take();
    t.send("s", Some("$MQTT.ack.1.1"), None, "x");
    assert_eq!(replies_to(&t.take(), "$MQTT.ack.1.1").len(), 1);
}

#[test]
fn streams_that_remove_consumed_messages_cannot_be_mirrored_or_sourced() {
    let mut t = TestEngine::new();
    for (name, retention) in [("W", "workqueue"), ("I", "interest")] {
        let subject = name.to_lowercase();
        stream(
            &mut t,
            json!({"name": name, "subjects": [subject], "retention": retention}),
        );
        let reply = t.request(
            "STREAM.CREATE.S",
            json!({"name": "S", "sources": [{"name": name}]}),
        );
        assert_eq!(error_code(&reply), 10052, "{reply}");
        let reply = t.request(
            "STREAM.CREATE.M",
            json!({"name": "M", "mirror": {"name": name}}),
        );
        assert_eq!(error_code(&reply), 10052, "{reply}");
    }
    // Created later: the source says why it takes nothing
    stream(&mut t, json!({"name": "S", "sources": [{"name": "X"}]}));
    stream(
        &mut t,
        json!({"name": "X", "subjects": ["x"], "retention": "workqueue"}),
    );
    t.publish("x", None, "1");
    assert_eq!(t.messages("S"), 0);
    let source = info(&mut t, "S")["sources"][0].clone();
    assert_eq!(source["error"]["err_code"], 10052, "{source}");
    // Nor can one that others read become such a stream
    stream(&mut t, json!({"name": "O", "subjects": ["o"]}));
    stream(&mut t, json!({"name": "A", "sources": [{"name": "O"}]}));
    let reply = t.request(
        "STREAM.UPDATE.O",
        json!({"name": "O", "subjects": ["o"], "retention": "interest"}),
    );
    assert_eq!(error_code(&reply), 10052, "{reply}");
}

#[test]
fn stream_subjects_that_overlap_only_partly_are_found() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "A", "subjects": ["o.*.c"]}));
    let reply = t.request(
        "STREAM.CREATE.B",
        json!({"name": "B", "subjects": ["o.b.*"]}),
    );
    assert_eq!(error_code(&reply), 10065, "{reply}");
}

#[test]
fn the_expected_sequence_can_be_that_of_another_subject() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s.>"]}));
    t.publish("s.a.1", None, "x");
    t.publish("s.b", None, "x");
    let expect = |seq: Option<u64>| {
        let seq = seq.map(|s| format!("Nats-Expected-Last-Subject-Sequence: {s}\r\n"));
        format!(
            "NATS/1.0\r\nNats-Expected-Last-Subject-Sequence-Subject: s.a.*\r\n{}\r\n",
            seq.unwrap_or_default()
        )
    };
    let refused = t.publish("s.b", Some(&expect(Some(2))), "y");
    assert_eq!(error_code(&refused), 10071, "{refused}");
    let refused = t.publish("s.b", Some(&expect(None)), "y");
    assert_eq!(error_code(&refused), 10193, "{refused}");
    assert_eq!(t.publish("s.b", Some(&expect(Some(1))), "y")["seq"], 3);
}

#[test]
fn an_older_message_is_found_after_the_newest_on_its_subject_was_deleted() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s.*"]}));
    t.publish("s.a", None, "old");
    t.publish("s.a", None, "new");
    t.request("STREAM.MSG.DELETE.S", json!({"seq": 2}));
    for i in 0..3_000 {
        t.send(&format!("s.k{i}"), None, None, "x");
    }
    let found = t.request("STREAM.MSG.GET.S", json!({"last_by_subj": "s.a"}));
    assert_eq!(found["message"]["seq"], 1, "{found}");
}

// --- Deleting and creating streams

#[test]
fn a_stream_whose_deletion_was_cut_short_does_not_come_back() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    stream(&mut t, json!({"name": "K", "subjects": ["k"]}));
    t.publish("s", None, "1");
    let kept = t.file("S");
    let copy = t.file(".deleted-0123456789abcdef");
    // Stopped first, as Windows does not rename a directory with open files
    t.engine.streams.clear();
    // Renamed, and killed before the files were removed
    std::fs::rename(&kept, &copy).unwrap();
    // And a creation that was cut short
    std::fs::create_dir(t.file("N")).unwrap();
    t.crash();
    assert!(!copy.exists());
    assert_eq!(t.request("STREAM.NAMES", Value::Null)["total"], 1);
    stream(&mut t, json!({"name": "N", "subjects": ["n"]}));

    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    assert_eq!(t.messages("S"), 0);
    t.publish("s", None, "1");
    let reply = t.request("STREAM.DELETE.S", Value::Null);
    assert_eq!(reply["success"], true);
    assert!(!kept.exists());
    let left: Vec<_> = t.file("").read_dir_utf8().unwrap().collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn a_stream_that_cannot_be_opened_is_not_replaced() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    t.publish("s", None, "1");
    let config = t.file("S/config.json");
    let good = std::fs::read(&config).unwrap();
    t.crash_and(|_| std::fs::write(&config, "not JSON").unwrap());
    let reply = t.request("STREAM.CREATE.S", json!({"name": "S", "subjects": ["s"]}));
    let text = reply["error"]["description"].as_str().unwrap();
    assert!(text.contains(t.file("S").as_str()), "{text}");
    assert!(text.contains("move the directory away"), "{text}");
    assert_eq!(std::fs::read(&config).unwrap(), b"not JSON");
    t.crash_and(|_| std::fs::write(&config, good).unwrap());
    assert_eq!(t.messages("S"), 1);
}

#[test]
fn an_update_that_failed_halfway_can_be_repeated() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "O", "subjects": ["o"]}));
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    // As if the disk were full once the new configuration is saved
    let blocked = t.file("S/sources.json");
    std::fs::create_dir(&blocked).unwrap();
    let config = json!({"name": "S", "subjects": ["s", "t"], "sources": [{"name": "O"}]});
    let failed = t.request("STREAM.UPDATE.S", config.clone());
    assert!(failed["error"].is_object(), "{failed}");
    std::fs::remove_dir(&blocked).unwrap();
    let done = t.request("STREAM.UPDATE.S", config);
    assert!(done["error"].is_null(), "{done}");
    t.publish("t", None, "x");
    assert_eq!(t.messages("S"), 1);
}

#[test]
fn a_stream_that_would_be_refused_now_can_still_be_created_again() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "O", "subjects": ["o.>"]}));
    let config =
        |filter: &str| json!({"name": "S", "sources": [{"name": "O", "filter_subject": filter}]});
    stream(&mut t, config("o.a"));
    // As an earlier version stored it
    t.crash_and(|dir| {
        let file = dir.join("S/config.json");
        let saved = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, saved.replace("\"o.a\"", "\"o.>.x\"")).unwrap();
    });
    for op in ["CREATE", "UPDATE"] {
        let same = t.request(&format!("STREAM.{op}.S"), config("o.>.x"));
        let filter = &same["config"]["sources"][0]["filter_subject"];
        assert_eq!(filter, "o.>.x", "{op}: {same}");
        let other = t.request(&format!("STREAM.{op}.S"), config("o.>.y"));
        assert_eq!(other["error"]["err_code"], 10145, "{op}: {other}");
    }
}

#[cfg(unix)]
#[test]
fn files_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    durable(&mut t, "S", "c", json!({}));
    t.publish("s", None, "1");
    let mut todo = vec![t.file("")];
    let mut seen = 0;
    while let Some(path) = todo.pop() {
        let metadata = std::fs::metadata(&path).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        let expected = if metadata.is_dir() { 0o700 } else { 0o600 };
        assert_eq!(mode, expected, "{path}: {mode:o}");
        seen += 1;
        if metadata.is_dir() {
            todo.extend(
                path.read_dir_utf8()
                    .unwrap()
                    .map(|e| e.unwrap().into_path()),
            );
        }
    }
    assert!(seen > 5);
}

/// An overflow would end the broker
#[test]
fn extreme_values_from_clients_do_no_harm() {
    let mut t = TestEngine::new();
    stream(
        &mut t,
        json!({"name": "S", "subjects": ["s.>"], "allow_direct": true, "max_age": i64::MAX}),
    );
    let extremes = [
        json!(i64::MAX),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(0),
        json!(-1),
    ];
    let fields = [
        "ack_wait",
        "backoff",
        "max_deliver",
        "max_ack_pending",
        "inactive_threshold",
        "opt_start_seq",
        "idle_heartbeat",
        "max_batch",
        "max_expires",
    ];
    for value in &extremes {
        for field in fields {
            let value = match field {
                "backoff" => json!([value, value]),
                _ => value.clone(),
            };
            let mut config = json!({"durable_name": "x", "ack_policy": "explicit", field: value});
            if field == "opt_start_seq" {
                config["deliver_policy"] = json!("by_start_sequence");
            }
            create_consumer(&mut t, "S", config);
            t.publish("s.a", None, "x");
            pull(&mut t, "S", "x", json!({"batch": 2, "no_wait": true}));
            t.engine.tick();
            t.restart();
            t.request("CONSUMER.DELETE.S.x", Value::Null);
        }
        durable(&mut t, "S", "c", json!({}));
        for field in ["batch", "expires", "max_bytes", "idle_heartbeat"] {
            pull(&mut t, "S", "c", json!({"batch": 1, field: value}));
        }
        for (api, field) in [
            ("STREAM.MSG.GET.S", "seq"),
            ("STREAM.MSG.DELETE.S", "seq"),
            ("STREAM.PURGE.S", "seq"),
            ("STREAM.PURGE.S", "keep"),
            ("CONSUMER.LIST.S", "offset"),
        ] {
            t.request(api, json!({field: value}));
            t.publish("s.a", None, "x");
        }
        for field in ["seq", "batch", "max_bytes", "up_to_seq"] {
            let request = json!({"multi_last": ["s.>"], "batch": 2, field: value});
            t.send(
                "$JS.API.DIRECT.GET.S",
                Some("other"),
                None,
                &request.to_string(),
            );
            let request = json!({"next_by_subj": "s.>", "seq": 1, "batch": 2, field: value});
            t.send(
                "$JS.API.DIRECT.GET.S",
                Some("other"),
                None,
                &request.to_string(),
            );
        }
        for payload in ["+ACK", "+TERM", "+WPI", "+NXT", "+NXT 18446744073709551615"] {
            for number in ["0", "18446744073709551615", "9223372036854775808"] {
                let ack = format!("$JS.ACK.S.c.{number}.{number}.{number}.{number}.{number}");
                t.send(&ack, Some("other"), None, payload);
            }
        }
        let headers = format!(
            "NATS/1.0\r\nNats-Expected-Last-Sequence: {value}\r\n\
             Nats-Expected-Last-Subject-Sequence: {value}\r\n\r\n"
        );
        t.publish("s.a", Some(&headers), "x");
        t.engine.tick();
        t.request("CONSUMER.DELETE.S.c", Value::Null);
    }
    durable(&mut t, "S", "c", json!({}));
    for delay in [
        "{\"delay\": 9223372036854775807}",
        "{\"delay\": -9223372036854775808}",
        "9223372036854775807h",
        "-9223372036854775808ns",
        "1e400h",
        ".",
        "",
    ] {
        t.publish("s.a", None, "x");
        for (_, ack) in t.fetch("S", "c", 1) {
            t.send(&ack, Some("other"), None, &format!("-NAK {delay}"));
        }
        t.engine.tick();
        t.restart();
    }
    assert!(t.consumer("S", "c").get("error").is_none());
}

// --- The queue and the thread

struct NoRouter;

impl Router for NoRouter {
    fn route(&self, _: &[u8], msg: Message) -> usize {
        assert!(&msg.payload[..] != b"panic", "as a defect would");
        1
    }

    fn has_interest(&self, _: &[u8]) -> bool {
        false
    }
}

fn message(subject: &str, payload: usize) -> Message {
    Message {
        subject: Bytes::from(subject.to_string()),
        reply: None,
        headers: None,
        payload: Bytes::from(vec![b'x'; payload]),
    }
}

const QUEUE_BYTES: usize = 4 * 1024 * 1024;
const MAX_QUEUE_BYTES: usize = DROP_AT * QUEUE_BYTES;

#[test]
fn the_queue_is_bounded_in_bytes() {
    let (tx, rx) = mpsc::channel();
    let js = JetStream {
        tx,
        queued: Arc::new(Queued::new(QUEUE_BYTES)),
        subjects: Arc::default(),
        failed: CancellationToken::new(),
    };
    // One of any size fits
    assert!(js.submit(message("s", 2 * MAX_QUEUE_BYTES)));
    assert!(js.backlog().is_some());
    assert!(!js.submit(message("s", 1)));
    let take = |rx: &mpsc::Receiver<Request>| {
        if let Ok(Request::Msg(msg)) = rx.try_recv() {
            js.queued.remove(queued_size(&msg));
        }
    };
    take(&rx);
    let mut accepted = 0;
    while js.submit(message("s", 100_000)) {
        accepted += 1;
    }
    assert!(
        (100..=MAX_QUEUE_BYTES / 100_000).contains(&accepted),
        "{accepted}"
    );
    // Publishers are held up long before that
    while js.backlog().is_some() {
        take(&rx);
        accepted -= 1;
    }
    assert!(accepted > 20, "{accepted}");
}

#[tokio::test]
async fn a_failure_of_the_engine_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let config = JetStreamConfig {
        runtime_dir: None,
        store_dir: Utf8PathBuf::from_path_buf(dir.path().to_path_buf()).unwrap(),
        sync_interval: Some(Duration::from_secs(60)),
    };
    let (js, thread) = JetStream::start(config, Arc::new(NoRouter)).unwrap();
    assert!(!js.failed().is_cancelled());
    let api = |subject: &str| Message {
        reply: Some(Bytes::from_static(b"reply")),
        ..message(subject, 0)
    };
    let mut request = api("$JS.API.STREAM.CREATE.S");
    request.payload = json!({"name": "S", "subjects": ["s"]}).to_string().into();
    js.submit(request);
    let mut request = api("$JS.API.CONSUMER.CREATE.S.c");
    request.payload = json!({"stream_name": "S", "config":
        {"durable_name": "c", "ack_policy": "explicit"}})
    .to_string()
    .into();
    js.submit(request);
    let mut request = api("$JS.API.CONSUMER.MSG.NEXT.S.c");
    request.payload = Bytes::from_static(b"{\"expires\": 60000000000}");
    js.submit(request);
    let mut msg = message("s", 0);
    msg.payload = Bytes::from_static(b"panic");
    js.submit(msg);
    tokio::time::timeout(Duration::from_secs(10), js.failed().cancelled())
        .await
        .expect("the failure to be noticed");
    assert!(thread.join().is_err());
}

#[tokio::test]
async fn a_shutdown_is_no_failure() {
    let dir = tempfile::tempdir().unwrap();
    let config = JetStreamConfig {
        runtime_dir: None,
        store_dir: Utf8PathBuf::from_path_buf(dir.path().to_path_buf()).unwrap(),
        sync_interval: None,
    };
    let (js, thread) = JetStream::start(config, Arc::new(NoRouter)).unwrap();
    js.shutdown();
    thread.join().unwrap();
    assert!(!js.failed().is_cancelled());
}

/// All streams wait for each file that one of them writes
#[test]
fn a_start_does_not_write_the_sources_of_streams_again() {
    let mut t = TestEngine::new();
    stream(&mut t, json!({"name": "S", "subjects": ["s"]}));
    stream(&mut t, json!({"name": "T", "sources": [{"name": "S"}]}));
    t.publish("s", None, "1");
    t.run_for(Duration::from_millis(50));
    assert_eq!(t.messages("T"), 1);
    t.engine.streams.get_mut("T").unwrap().flush().unwrap();
    assert!(!t.file("S/sources.json").exists());
    assert!(t.file("T/sources.json").exists());

    t.crash();
    // Would be written again if it was thought to have changed
    std::fs::remove_file(t.file("T/sources.json")).unwrap();
    t.run_for(Duration::from_millis(50));
    assert!(!t.file("S/sources.json").exists());
    assert!(!t.file("T/sources.json").exists());

    // Still written when it changes
    t.publish("s", None, "2");
    t.run_for(Duration::from_millis(50));
    t.engine.streams.get_mut("T").unwrap().flush().unwrap();
    assert!(t.file("T/sources.json").exists());
    assert_eq!(t.messages("T"), 2);
}
