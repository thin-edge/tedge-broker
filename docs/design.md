# Design

## Overview

- One tokio task per client connection, reading client operations and writing outbound messages.
  There is no separate writer task, which keeps idle connections small.
- Messages are routed by pushing a shared, reference-counted message into a bounded channel per subscriber connection.
  A client that lets that channel fill up is disconnected as a slow consumer.
- Subscriptions are kept in a trie of subject tokens (`sublist.rs`) with separate branches for `*` and `>`.
- JetStream runs on one thread that owns every stream and consumer, so the
  stores need no locks. Connections hand it API requests, acks and publishes
  to stream subjects. It handles everything queued, syncs once if
  `sync_interval: always`, and then sends all the publish acks: one fsync
  covers many publishes.
- MQTT connections (`src/mqtt/`) use the same subscription index and
  per-connection channels as NATS connections. A persistent session keeps its
  subscriptions and its channel while the client is offline, so messages for
  it queue up without any extra routing. Its subscriptions also write each
  QoS 1/2 delivery to the session journal as it is routed. An MQTT publish to
  a stream subject carries an internal reply subject, `$MQTT.ack.<id>.<n>`,
  so JetStream's publish ack comes back to the connection, which then sends
  the PUBACK.
- The broker reports nats-server version 2.11.0 in `INFO` because client
  libraries choose API variants by server version.

## Topics and subjects

MQTT clients and NATS clients see the same messages. The topic `te/device/main/m/env`
is the subject `te.device.main.m.env`, mapped as nats-server does, which
refuses topics with spaces:

| MQTT | NATS |
|---|---|
| level separator `/` | token separator `.` |
| `.` inside a level | `//` |
| empty level (`a//b`) | token `/` (`a./.b`) |
| space | `/%20` (`my topic` is `my/%20topic`) |
| `+` and `#` | `*` and `>`; `a/#` subscribes to `a` and `a.>` |

So a JetStream stream on `te.>` stores what MQTT clients publish on `te/#`.
Messages from NATS clients reach MQTT subscribers at QoS 0.
Subjects that start with `$` (such as `$JS.API...`) are only delivered for MQTT
filters that start with `$` too, and subjects that are no valid MQTT topic, such
as `a.+`, are not sent to MQTT clients.
Topics have at most 200 level separators, as in mosquitto, and NATS subjects
at most 256 tokens.

## MQTT sessions and storage

With JetStream configured, MQTT QoS 1 and 2 survive a crash of the broker:

- A PUBACK (or PUBREC) is sent only once every stream that captures the topic
  has stored the message. PUBACKs keep the order of the publishes.
- QoS 1 and 2 messages for a persistent session are appended to a journal,
  `<store_dir>/mqtt-queue/`, before the publisher is acknowledged, and removed
  when the subscriber acknowledges them. On start, what is left is queued
  again for its session.
- Retained messages are kept in a log too, `<store_dir>/mqtt-retained/`:
  setting one appends a record and deletes the one it replaces, clearing one
  deletes its record, and the PUBACK waits for these writes. A client that
  subscribes gets them as it takes them: they are not queued for its session.
- Subscriptions of persistent sessions are saved to `<store_dir>/mqtt.dat`
  before the SUBACK.

A log frees a segment only once everything before it is deleted, so one
old record (a message owed to a device that stays offline, a retained
message that never changes) would keep all later segments. Both logs
therefore move their oldest record to the end once they span more than
twice the live records plus 1,024; moved records keep their original order.

Without `sync_interval: always`, "stored" survives a crash of the broker but
not a power cut. With it, the broker syncs to disk before acknowledging.

To spare flash storage, both logs have two tiers: a new record goes to a
directory in RAM (`runtime_dir`, or that of a systemd unit with `RuntimeDirectory=`), and only what is still live
after half the sync interval moves to `store_dir`, which is then synced.
Messages delivered before that never reach the disk. A crash loses nothing, a
power cut what is younger than the interval. Without a tmpfs, or with
`sync_interval: always`, records go straight to `store_dir`.

Each session queues up to 10,000 messages and keeps up to 100 QoS 1/2
messages in flight. When the queue of a connected client is full, the
publishing connection (MQTT or NATS) stops reading until there is room, so
the publisher slows down instead of losing messages; its PUBACKs wait too.
If it reconnects meanwhile, what it sends then waits behind these messages.
A client that makes no room for 5 seconds is marked as lagging, and messages
for it are dropped until it empties its queue, so a stuck client cannot hold
up publishers for long: these 5 seconds are for everything a publisher sent at
once, however many clients are stuck. A client that takes no data for
60 seconds is disconnected; its QoS 1 and 2 messages are sent again when it
resumes its session. An offline session's queue is not drained, so new
messages for it are dropped once it is full (mosquitto's
`max_queued_messages`, 1,000 by default). It holds QoS 1 and 2 messages only.

What is queued also has limits in bytes, for each session and for all of them
together, which follow the RAM of the device (`src/limits.rs`), as do the buffers
of JetStream and of the journals. Offline sessions get three quarters of the sum
at most, and a connected client can always have a few messages waiting, so that
sessions left behind do not hold up the others.

Streams are stored under `store_dir` in `src/store/`'s format: append-only
segment files with a CRC per record, and recovery that truncates a write cut
short by a crash. A segment is removed once all its messages are deleted. On
a full disk deleting the oldest messages of a stream makes room: if no new
segment can be started, delete records go to the last one although it is full.
If an older message stays, such as one in flight, the delete records of those
after it have to be on disk first, and there may be no room for them until that
message goes too. A message that a newer one may replace stays until there is
room, so that a crash does not take both. That is also so for a purge that keeps
some, and for all records of the two MQTT logs.
A stream also opens on a full disk. If it lost its last messages in a power cut,
it takes new ones only once its consumers are saved: they may have delivered what
was lost, and would take the new messages, with the same sequences, for those.
`examples/store_tool.rs` drives the store on its own for
crash testing and benchmarks:

```sh
cargo run --release --example store_tool -- bench /tmp/s 1000 100000 128
```

## Limits

What a queue may take depends on the memory of the device, or of its container or
service if that has less: see [configuration.md](configuration.md#limits) for the
settings, and `src/limits.rs` for the reasons. What is queued takes about three times its
size in memory. The counter that all sessions share is only updated once a session's part
changed by a 256th of the limit, as it is on the path of every message.

## The code

| Module | What it does |
|---|---|
| `lib.rs`, `config.rs`, `local.rs`, `client.rs` | The interface for other programs, and the settings |
| `main.rs` | The program: options, signals, log |
| `conf.rs` | Reads the format of the configuration file |
| `server.rs`, `protocol.rs`, `sublist.rs` | NATS connections, routing and subscriptions |
| `jetstream/` | Streams and consumers, and their API |
| `mqtt/` | MQTT connections, sessions, retained messages and their journals |
| `store/` | The segment files everything is stored in |
| `state_dir.rs`, `runtime_dir.rs` | The directories on disk and in RAM, and the version of their format |
| `auth/`, `security.rs` | Users, accounts, permissions, JWTs, TLS |
| `leaf/` | Connections to a NATS hub, as a leaf node |
| `websocket.rs`, `mqtt_listener.rs`, `interface.rs` | More listeners |
| `limits.rs`, `pages.rs` | Memory: queues, and the pages of the program |
| `privileges.rs` | Switching from root to another user |
| `fuzzing.rs` | Entry points for `fuzz/` |
