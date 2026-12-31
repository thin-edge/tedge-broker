# Changelog

What operators, and programs that embed the broker, notice. Versions follow
[semantic versioning](https://semver.org).

## Unreleased

The first version as a repository of its own: a broker for MQTT 5, 3.1.1 and 3.1, and for
NATS with JetStream, key/value buckets, the object store and leaf nodes, as a program and as
a Rust library.

### Known problems

- **A power cut can lose messages that were confirmed**, even with `sync_interval: always`, in
  a rare case: after a purge, or after its limits removed more than 256 messages from a
  stream that is small enough to have only one file.
- **A full disk may not get free again.** The broker may then be unable to delete from a
  stream, also what consumers have acknowledged, and cannot store new messages.
