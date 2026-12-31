//! The broker as a program embeds it, with nothing but its public interface

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use tedge_broker::client::Client;
use tedge_broker::client::ClientOptions;
use tedge_broker::config::AuthConfig;
use tedge_broker::config::MqttListenerConfig;
use tedge_broker::config::TlsConfig;
use tedge_broker::Config;
use tedge_broker::RunningBroker;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// A port that is free now
fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn local(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn config(state: &Path, nats: u16, mqtt: u16) -> Config {
    let state = state.join("state").try_into().unwrap();
    Config::local(local(nats), local(mqtt), state)
}

/// A broker with one more MQTT listener
async fn start_with(state: &Path, listener: MqttListenerConfig) -> anyhow::Result<RunningBroker> {
    let mut config = config(state, free_port(), free_port());
    config.broker.mqtt.as_mut().unwrap().listeners = vec![listener];
    tedge_broker::start(config).await
}

fn listener(port: u16) -> MqttListenerConfig {
    let mut listener = MqttListenerConfig::new("clients of the test", port);
    listener.address = Some(local(port).ip());
    listener
}

/// CONNECT, MQTT 3.1.1, clean session, client id "c", and a user name and password if given
fn connect_packet(login: Option<(&str, &str)>) -> Vec<u8> {
    let mut body = vec![0, 4, b'M', b'Q', b'T', b'T', 4, 0x02, 0, 60, 0, 1, b'c'];
    if let Some((user, password)) = login {
        body[7] |= 0xC0;
        for field in [user, password] {
            body.extend_from_slice(&(field.len() as u16).to_be_bytes());
            body.extend_from_slice(field.as_bytes());
        }
    }
    let mut packet = vec![0x10, body.len() as u8];
    packet.extend(body);
    packet
}

/// The return code of the CONNACK, or None if there was none
async fn connack(port: u16, login: Option<(&str, &str)>) -> Option<u8> {
    let mut client = TcpStream::connect(local(port)).await.unwrap();
    client.write_all(&connect_packet(login)).await.unwrap();
    let mut connack = [0; 4];
    let read = timeout(Duration::from_secs(5), client.read_exact(&mut connack));
    let read = read.await.expect("an answer");
    (read.is_ok() && connack[0] == 0x20).then_some(connack[3])
}

async fn connect_once_open(port: u16) -> TcpStream {
    let connected = async {
        loop {
            match TcpStream::connect(local(port)).await {
                Ok(client) => return client,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    };
    timeout(Duration::from_secs(10), connected)
        .await
        .expect("the listener is opened")
}

#[tokio::test]
async fn a_port_in_use_is_reported_as_such() {
    let state = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let main = tedge_broker::start(config(state.path(), free_port(), port)).await;
    assert!(tedge_broker::is_port_in_use(&main.err().expect("an error")));
}

#[tokio::test]
async fn a_listener_that_may_wait_is_opened_once_its_port_is_free() {
    let state = tempfile::tempdir().unwrap();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let err = start_with(state.path(), listener(port)).await.err();
    assert!(tedge_broker::is_port_in_use(&err.expect("an error")));

    let mut waiting = listener(port);
    waiting.wait = true;
    let broker = start_with(state.path(), waiting).await.unwrap();
    drop(taken);

    drop(connect_once_open(port).await);
    assert_eq!(connack(port, None).await, Some(0));
    broker.stop().await.unwrap();
}

#[tokio::test]
async fn a_broker_that_waits_for_an_interface_starts_and_stops() {
    let state = tempfile::tempdir().unwrap();
    let mut listener = MqttListenerConfig::new("clients of the test", free_port());
    listener.interface = Some("no-such-interface0".to_string());
    assert!(start_with(state.path(), listener.clone()).await.is_err());

    listener.wait = true;
    let broker = start_with(state.path(), listener).await.unwrap();
    timeout(Duration::from_secs(10), broker.stop())
        .await
        .expect("it does not wait forever")
        .unwrap();
}

#[tokio::test]
async fn a_mistake_in_the_settings_of_a_listener_that_waits_is_reported_at_once() {
    let state = tempfile::tempdir().unwrap();
    let mut listener = MqttListenerConfig::new("clients of the test", free_port());
    listener.interface = Some("no-such-interface0".to_string());
    listener.wait = true;
    listener.tls = Some(TlsConfig::new("/no/such.pem", "/no/such.key", None));
    let err = start_with(state.path(), listener).await.err();
    let err = format!("{:#}", err.expect("an error"));
    assert!(err.contains("clients of the test"), "{err}");
}

#[tokio::test]
async fn a_listener_takes_the_users_of_a_mosquitto_password_file() {
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join("passwords");
    // alice/s3cret, written by mosquitto_passwd
    std::fs::write(
        &file,
        "alice:$7$1000$GdU8u3V78y393U9iH9s06pn3qIHTdu1AZ2c1J9qFCJCvBkXNp55YwK6BY/BRoCiTGpEexPUWBUdu64nmgxOyNg==$QNgBD9YfFVZue6KQfLBxx1rLsIa/toxPEdgjQH4oVykxaJAcXbzwWjHQ0HcVkz6ERGR2x0sqQxBlG4wchzTgug==\n",
    )
    .unwrap();
    let (main, extra) = (free_port(), free_port());
    let mut config = config(state.path(), free_port(), main);
    let mut listener = listener(extra);
    listener.auth = Some(AuthConfig::password_file(file.to_str().unwrap()));
    config.broker.mqtt.as_mut().unwrap().listeners = vec![listener];
    let broker = tedge_broker::start(config).await.unwrap();

    assert_eq!(connack(extra, Some(("alice", "s3cret"))).await, Some(0));
    assert_ne!(connack(extra, Some(("alice", "wrong"))).await, Some(0));
    assert_ne!(connack(extra, None).await, Some(0));
    // The main listener stays open to anyone, as mosquitto's does
    assert_eq!(connack(main, None).await, Some(0));
    broker.stop().await.unwrap();
}

#[tokio::test]
async fn a_listener_with_tls_does_not_serve_clients_without() {
    let state = tempfile::tempdir().unwrap();
    let server = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let [cert, key] = ["server.pem", "server.key"].map(|file| state.path().join(file));
    std::fs::write(&cert, server.cert.pem()).unwrap();
    std::fs::write(&key, server.signing_key.serialize_pem()).unwrap();
    let port = free_port();
    let mut listener = listener(port);
    listener.tls = Some(TlsConfig::new(
        cert.to_str().unwrap(),
        key.to_str().unwrap(),
        None,
    ));
    let broker = start_with(state.path(), listener).await.unwrap();

    assert_eq!(connack(port, None).await, None);

    let mut roots = rustls::RootCertStore::empty();
    roots.add(server.cert.der().clone()).unwrap();
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tcp = TcpStream::connect(local(port)).await.unwrap();
    let mut client = tokio_rustls::TlsConnector::from(std::sync::Arc::new(tls))
        .connect("localhost".try_into().unwrap(), tcp)
        .await
        .unwrap();
    client.write_all(&connect_packet(None)).await.unwrap();
    let mut connack = [0; 4];
    client.read_exact(&mut connack).await.unwrap();
    assert_eq!(connack, [0x20, 2, 0, 0]);
    broker.stop().await.unwrap();
}

/// Whether it is open from the start or later: the API of JetStream is not for its clients
#[tokio::test]
async fn clients_of_another_listener_may_not_administrate_the_broker() {
    let state = tempfile::tempdir().unwrap();
    let nats = free_port();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (early, late) = (free_port(), taken.local_addr().unwrap().port());
    let mut config = config(state.path(), nats, free_port());
    let mut waiting = listener(late);
    waiting.wait = true;
    config.broker.mqtt.as_mut().unwrap().listeners = vec![listener(early), waiting];
    let broker = tedge_broker::start(config).await.unwrap();
    drop(taken);
    let options = ClientOptions {
        url: format!("nats://127.0.0.1:{nats}"),
        ..Default::default()
    };
    let mut admin = Client::connect(&options).await.unwrap();
    let stream = serde_json::json!({"name": "TEST", "subjects": ["test.>"], "storage": "file"});
    admin.ensure_stream(stream).await.unwrap();

    for port in [early, late] {
        let mut client = connect_once_open(port).await;
        // CONNECT with MQTT 5, a clean start and the client id c
        client
            .write_all(b"\x10\x0e\x00\x04MQTT\x05\x02\x00\x3c\x00\x00\x01c")
            .await
            .unwrap();
        let mut head = [0; 2];
        client.read_exact(&mut head).await.unwrap();
        assert_eq!(head[0], 0x20);
        let mut rest = vec![0; usize::from(head[1])];
        client.read_exact(&mut rest).await.unwrap();
        // PUBLISH with QoS 1, the packet id 7 and the response topic r
        let topic = b"$JS/API/STREAM/DELETE/TEST";
        let mut body = vec![0, topic.len() as u8];
        body.extend_from_slice(topic);
        body.extend_from_slice(&[0, 7, 4, 0x08, 0, 1, b'r']);
        let mut packet = vec![0x32, body.len() as u8];
        packet.extend(body);
        client.write_all(&packet).await.unwrap();
        client.read_exact(&mut head).await.unwrap();
        assert_eq!(head[0], 0x40);
        let mut ack = vec![0; usize::from(head[1])];
        client.read_exact(&mut ack).await.unwrap();
        assert_eq!(ack.get(2), Some(&0x87), "not authorized");

        tokio::time::sleep(Duration::from_millis(200)).await;
        let info = admin
            .request(
                "$JS.API.STREAM.INFO.TEST",
                None,
                b"",
                Duration::from_secs(2),
            )
            .await
            .unwrap();
        assert!(!String::from_utf8_lossy(&info.payload).contains("stream not found"));
    }
    broker.stop().await.unwrap();
}

#[tokio::test]
async fn the_program_can_publish_and_subscribe_without_a_connection() {
    let state = tempfile::tempdir().unwrap();
    let broker = tedge_broker::start(config(state.path(), free_port(), free_port()))
        .await
        .unwrap();
    let client = broker.local_client().unwrap();
    assert!(!client.has_subscribers("a/b"));
    let mut received = client.subscribe(&["a/+", "x/#"], 4).unwrap();
    assert!(client.has_subscribers("a/b"));

    client.publish("a/b", "1", 1, true).unwrap();
    client.publish("other", "2", 1, false).unwrap();
    client.publish("x/y//z", "3", 0, false).unwrap();

    for expected in [("a/b", "1"), ("x/y//z", "3")] {
        let message = timeout(Duration::from_secs(5), received.recv()).await;
        let message = message.expect("a message").unwrap();
        assert_eq!(
            (message.topic.as_str(), &message.payload[..]),
            (expected.0, expected.1.as_bytes())
        );
    }
    assert!(received.try_recv().is_none());
    assert_eq!(client.retained("a/b").as_deref(), Some(&b"1"[..]));
    assert_eq!(client.retained("x/y//z"), None);

    drop(received);
    assert!(!client.has_subscribers("a/b"));
    broker.stop().await.unwrap();
}

#[tokio::test]
async fn an_invalid_topic_is_an_error_and_leaves_nothing_subscribed() {
    let state = tempfile::tempdir().unwrap();
    let broker = tedge_broker::start(config(state.path(), free_port(), free_port()))
        .await
        .unwrap();
    let client = broker.local_client().unwrap();
    assert!(client.publish("a/+", "", 0, false).is_err());
    let err = client.subscribe(&["a/b", "a/#/b"], 4).err().unwrap();
    assert!(err.to_string().contains("a/#/b"), "{err}");
    assert!(!client.has_subscribers("a/b"));
    broker.stop().await.unwrap();
}

#[tokio::test]
async fn brokers_run_side_by_side_and_can_be_started_again() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (nats, mqtt) = (free_port(), free_port());
    let first = tedge_broker::start(config(one.path(), nats, mqtt))
        .await
        .unwrap();
    let second = tedge_broker::start(config(two.path(), free_port(), free_port()))
        .await
        .unwrap();

    let mut received = second
        .local_client()
        .unwrap()
        .subscribe(&["a/b"], 4)
        .unwrap();
    let publisher = first.local_client().unwrap();
    publisher.publish("a/b", "of the first", 1, true).unwrap();
    first.stop().await.unwrap();
    assert!(received.try_recv().is_none());
    assert_eq!(second.local_client().unwrap().retained("a/b"), None);

    // On the same ports, with what the first one stored
    let again = tedge_broker::start(config(one.path(), nats, mqtt))
        .await
        .unwrap();
    let retained = again.local_client().unwrap().retained("a/b");
    assert_eq!(retained.as_deref(), Some(&b"of the first"[..]));
    again.stop().await.unwrap();
    second.stop().await.unwrap();
}
