# Changelog

What operators, and programs that embed the broker, notice. Versions follow
[semantic versioning](https://semver.org).

## 0.1.0 (2027-01-01)

The first version as a repository of its own: a broker for MQTT 5, 3.1.1 and 3.1, and for
NATS with JetStream, key/value buckets, the object store and leaf nodes, as a program and as
a Rust library.

### Known problems

- **A power cut can lose messages that were confirmed**, even with `sync_interval: always`, in
  a rare case: after a stream was purged, or after its limits removed more than 256 messages
  while it had only one file.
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
- **A crash or a power cut can lose the last value of a key**, right after a new one was stored:
  the old one may be gone from the disk before the new one is there. This affects key/value
  buckets, and other streams with `max_msgs_per_subject` or rollups.
- **Deleted messages can come back after a restart** if the system refused to remove a file, for
  example because of an error of the disk.
