# tedge-broker

A message broker for small devices. MQTT clients and [NATS](https://docs.nats.io/) clients
use it at the same time and see the same messages, and
[JetStream](https://docs.nats.io/nats-concepts/jetstream) streams keep them for later. It is
written in Rust, and made for [thin-edge.io](https://thin-edge.io), which can use it
in place of mosquitto.

> **Status:** not ready for production. Everything in [COMPATIBILITY.md](COMPATIBILITY.md) is
> tested, but it has not run on devices in production. Releases before 1.0 are previews to
> try out, with the known problems in [CHANGELOG.md](CHANGELOG.md).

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

## Try it

Each [release](https://github.com/thin-edge/tedge-broker/releases) has an archive for each of
these systems, with the program, its licenses and a configuration to start with:

| `uname -sm` | Archive |
|---|---|
| `Linux x86_64` | `x86_64-unknown-linux-musl` |
| `Linux aarch64` | `aarch64-unknown-linux-musl` |
| `Linux armv7l` | `armv7-unknown-linux-musleabihf` |
| `Linux armv6l` | `arm-unknown-linux-musleabihf`, or `arm-unknown-linux-musleabi` without hardware floating point |
| `Linux i686` | `i686-unknown-linux-musl` |
| `Linux riscv64` | `riscv64gc-unknown-linux-musl` |
| `Darwin arm64` | `aarch64-apple-darwin` |
| `Darwin x86_64` | `x86_64-apple-darwin` |

Those with `musl` run on every Linux. The ones with `gnu` in place of `musl` use the glibc of
the system, 2.17 or later (2.27 on riscv64). If there is no release or no archive for
your system, as for Windows, build the broker [from its source](#running-it).

Download the one for your system and check it. On macOS, use `curl` as here: the programs are
not signed by a known developer, and macOS refuses to start such a program if a browser
downloaded it.

```sh
version=0.1.0
target=aarch64-unknown-linux-musl
url=https://github.com/thin-edge/tedge-broker/releases/download/v$version
curl -fLO "$url/tedge-broker-$version-$target.tar.gz" -O "$url/SHA256SUMS"
grep -F -- "-$target.tar.gz" SHA256SUMS | sha256sum -c    # on macOS: shasum -a 256 -c
tar -xzf "tedge-broker-$version-$target.tar.gz"
cd "tedge-broker-$version-$target"
```

Start it. These are not the usual ports 4222 and 1883, so it leaves a broker that runs already
alone. It listens on 127.0.0.1 only, and stores in the current directory:

```sh
./tedge-broker -c tedge-broker.conf --nats 14222 --mqtt 11883
```

MQTT and NATS clients see the same messages. The levels of a name are separated by `/` in
MQTT, and by `.` in NATS. In a second terminal, subscribe with one of these, from the clients
of [mosquitto](https://mosquitto.org/download/) and of [NATS](https://github.com/nats-io/natscli):

```sh
mosquitto_sub -h 127.0.0.1 -p 11883 -v -t 'demo/#'
nats --server 127.0.0.1:14222 sub 'demo.>'
```

and publish with both in a third one:

```sh
mosquitto_pub -h 127.0.0.1 -p 11883 -t demo/mqtt -m hello
nats --server 127.0.0.1:14222 pub demo.nats hello
```

## Running it

From the source, with the Rust version in [rust-toolchain.toml](rust-toolchain.toml):

```sh
cargo run --release -- -c broker.conf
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

The broker is a library as well, which is how thin-edge.io is to use it. It is not on crates.io
yet:

```toml
tedge_broker = { git = "https://github.com/thin-edge/tedge-broker", tag = "v0.1.0", default-features = false }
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

[Apache License 2.0](LICENSE.txt). The archives of a release list the code of others in the
program, with its licenses, in `THIRD-PARTY-LICENSES.txt`.
