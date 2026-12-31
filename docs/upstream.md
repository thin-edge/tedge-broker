# Changes of nats-server

nats-server defines how the broker behaves towards NATS clients. For each of its releases,
this says which changes apply here. The skill `upstream-sync` describes how it is done, and the
decisions mean:

- **applies**: changed here too
- **covered**: was right here already, with a test that shows it
- **not affected**: cannot happen here, for the reason given
- **open**: applies, with an issue for it
- **out of scope**: about something the broker does not have

The tests run against the version in `tests/nats-server-version`.

## 2.15.3 and earlier

The broker was written against the behavior of 2.15.3, which the conformance suite checks. Its
release notes, and those before it, have not been gone through entry by entry.
