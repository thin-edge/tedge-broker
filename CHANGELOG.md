# Changelog

What operators, and programs that embed the broker, notice. Versions follow
[semantic versioning](https://semver.org).

## Unreleased

The first version as a repository of its own: a broker for MQTT 5, 3.1.1 and 3.1, and for
NATS with JetStream, key/value buckets, the object store and leaf nodes, as a program and as
a Rust library.

### Known problems

- **A power cut can lose messages that were confirmed**, even with `sync_interval: always`, in
  a rare case: after a stream was purged, or after its limits removed more than 256 messages
  while it had only one file.
- **A full disk may not get free again by itself.** Messages that are acknowledged or deleted
  usually make room. In these cases there has to be some room first, and until then no new
  messages can be stored:
  - an older message of the stream still waits, such as one that is not acknowledged yet,
  - the stream is small enough to have only one file, or is purged as a whole,
  - the space is taken by what is stored for MQTT sessions and by retained messages,
  - the system refuses to remove a file on a full disk, which was seen on macOS (APFS) only.
- **A stream may be missing after a start on a full disk**, until there is room and the broker
  is started again. Its messages are not lost.
