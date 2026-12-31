# tedge-broker

A message broker for small devices. MQTT clients and [NATS](https://docs.nats.io/) clients
use it at the same time and see the same messages, and
[JetStream](https://docs.nats.io/nats-concepts/jetstream) streams keep them for later. It is
written in Rust, and made for [thin-edge.io](https://thin-edge.io), which can use it
in place of mosquitto.

> **Status:** not released yet. Everything in [COMPATIBILITY.md](COMPATIBILITY.md) is
> tested, but it has not run on devices in production.

NATS is a trademark of its owner. This project is compatible with NATS clients, and
not affiliated with the NATS project.

## What it does

- core NATS: `PUB`, `HPUB`, `SUB`, `UNSUB` (including auto-unsubscribe), `PING`/`PONG`,
  `*` and `>` wildcards, queue groups, request/reply, headers, no-responders
- JetStream (`$JS.API`): streams with `max_msgs`/`max_bytes`/`max_age`/`max_msgs_per_subject`
  limits, discard old or new, work-queue retention, dedupe by `Nats-Msg-Id`,
  `Nats-Expected-*` headers, purge (whole or by subject), message get and direct get
- consumers: durable and ephemeral, pull and push, every deliver policy,
  `explicit`/`all`/`none` acks, redelivery after `ack_wait`, idle heartbeats,
  pull request limits, pause, flow control
- mirrors and sources, rollup headers, interest retention, deny flags, purge
  options, direct get batches
- key/value buckets and the object store through the standard client libraries
- MQTT 5, 3.1.1 and 3.1 on the same subjects and sessions: QoS 0, 1 and 2,
  retained messages, wills (with delay), persistent sessions with expiry,
  properties, reason codes, topic aliases, subscription options and
  identifiers, shared subscriptions (`$share/...`), message expiry
- NATS and MQTT over websockets (ws and wss)
- TLS (rustls) on every listener, client certificates (`verify`), users picked by
  client certificate (`verify_and_map`), users with plain, bcrypt or
  mosquitto `password_file` passwords, NKEYs, a token, `no_auth_user`,
  publish/subscribe permissions, `allow_responses`, accounts with exports and
  imports, and operator mode (JWTs), as in nats-server
- leaf node remotes to a NATS hub, with a JetStream domain

It runs on a board that has 33 MiB of memory for Linux, writes next to nothing to the flash while messages are
only passed on, and is a single static program of less than 5 MB.
[COMPATIBILITY.md](COMPATIBILITY.md) lists each feature against nats-server and
mosquitto, and what is missing. Clustering is out of scope.

## Running it

```sh
cargo run -- -c broker.conf
```

with the configuration file

```
listen: 127.0.0.1:4222
jetstream {
  store_dir: "/var/lib/tedge-broker"
}
mqtt {
  listen: 127.0.0.1:1883
}
```

Any NATS or MQTT client works with it, for example `nats sub '>'` and
`mosquitto_pub -t te/demo -m hello`. [docs/configuration.md](docs/configuration.md) lists
the settings. `tedge-broker --help` shows the options that change the ports and
directories of the file. SIGTERM, SIGINT and SIGQUIT stop the broker and save its state.

## Embedding it

The broker is a library as well, which is how thin-edge.io uses it:

```toml
tedge_broker = { version = "0.1", default-features = false }
```

```rust
let config = tedge_broker::Config::local(nats_address, mqtt_address, state_dir);
let broker = tedge_broker::start(config).await?;
// Publishes and subscribes without a connection; None without MQTT
let client = broker.local_client();
broker.stop().await?;
```

It depends on nothing of thin-edge.io, and leaves the program in charge: it handles no
signals, sets no logger, and never ends the process. It runs on Linux, macOS and Windows.

To fit into thin-edge.io, it has the same Rust version, dependencies and targets, which
`just alignment` checks. Linux programs are built for musl (static) and for glibc 2.17 and
later.

## Working on it

```sh
just check            # formatting, lints and unit tests: before every commit
just conformance      # the same tests against this broker and the reference brokers
```

[AGENTS.md](AGENTS.md) has the rules, for people as much as for the AI agents that maintain
the broker. [docs/design.md](docs/design.md) describes how it works.

## License

[Apache License 2.0](LICENSE.txt)
