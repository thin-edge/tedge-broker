# Changelog

What operators, and programs that embed the broker, notice. Versions follow
[semantic versioning](https://semver.org).

## 0.1.0 (2027-01-01)

The first version as a repository of its own: a broker for MQTT 5, 3.1.1 and 3.1, and for
NATS with JetStream, key/value buckets, the object store and leaf nodes, as a program and as
a Rust library.

### Known problems

- **A power cut can lose messages that were confirmed.** By default those of the last minute, as
  the broker syncs to the disk once a minute: see `sync_interval` in
  [the configuration](https://github.com/thin-edge/tedge-broker/blob/v0.1.0/docs/configuration.md#jetstream).
  With `sync_interval: always` none should be lost, except by the bugs below.
- **After a purge and a power cut, a stream can lose new messages**, also those that it confirms
  after the restart. It happens if the power fails before the messages stored shortly before the
  purge are synced. A rollup of the whole stream can do the same, and so can limits that removed
  more than 256 messages from a stream with only one file. It is rare with
  `sync_interval: always`, and more likely with the default.
- **A power cut, and rarely a crash, can lose the last value of a key** if a new one was stored
  shortly before, by default within the last minute: the old one may be gone from the disk before
  the new one is there. This affects key/value buckets, the object store, and other streams with
  `max_msgs_per_subject` or rollups. A retained MQTT message is
  affected only if the new one could not be written, as on a full disk.
- **A consumer can miss new messages after a restart** in two rare cases: its file could not be
  read at one start but can be at the next, or it was deleted while the disk was full, and a
  crash followed by a power cut brings it back.
- **A full disk may not get free again by itself.** Acknowledging or deleting the oldest
  messages of a stream makes room, but not always. Until there is room, no new messages can be
  stored:
  - If an older message still waits, such as one that is not acknowledged yet, those after it
    may make room only once it is gone too.
  - What a newer message replaces stays, as in key/value buckets, and also with a purge that
    keeps some messages.
  - Some room is needed first for a stream that is small enough to have only one file, to
    purge a whole stream, and for what is stored for MQTT sessions and retained messages.
  - The system may refuse to remove a file on a full disk. This was seen on macOS (APFS) only.
- **If the system refuses to remove a file**, for example because of an error of the disk, or on a
  full disk with macOS (APFS), deleted or acknowledged messages can come back after a restart. If
  it still refuses at the start, the stream is missing until the file can be removed and the
  broker is started again. The same goes for the messages queued for MQTT sessions and for
  retained messages. What is on the disk is not lost.
