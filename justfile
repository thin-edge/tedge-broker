# Lists the tasks
default:
    @just --list

# The quick checks: before every commit
check: format-check lint test

# Formats Rust and TOML files
format:
    cargo +nightly fmt
    taplo fmt
    cd tests/bench && gofmt -w .
    cd tests/conformance && gofmt -w .

format-check:
    cargo +nightly fmt --check
    taplo fmt --check
    typos

# Clippy for every set of features, and the Go tools
lint:
    cargo clippy --locked --all-targets --all-features -- -D warnings
    cargo clippy --locked --all-targets -- -D warnings
    cargo clippy --locked --all-targets --no-default-features -- -D warnings
    cd tests/bench && go vet ./...
    cd tests/conformance && go vet ./...
    scripts/check-embeddable.sh

# Compiles everything for Windows, where CI runs the tests (needs cargo-zigbuild and zig)
windows:
    rustup target add x86_64-pc-windows-gnu
    CARGO_PROFILE_DEV_DEBUG=0 cargo zigbuild --locked --target x86_64-pc-windows-gnu --all-targets

# Unit and integration tests, such as `just test journal`
test *FILTER:
    cargo nextest run --locked --all-features --no-tests=warn {{ FILTER }}

# The conformance suite against this broker. GO_TEST_FLAGS="-run TestMQTT5_" for a part
conformance: nats-server
    cargo build --locked
    BROKER_NATS_BIN={{ justfile_directory() }}/.tools/nats-server tests/conformance/run.sh tedge-broker target/debug/tedge-broker

# The same against a reference: `just reference nats` or `just reference mosquitto`
reference KIND: nats-server
    tests/conformance/run.sh {{ KIND }} "{{ if KIND == "nats" { ".tools/nats-server" } else { "$(command -v mosquitto)" } }}"

# `just compare TestLeaf_Deny v2.15.3` runs them against that older nats-server too
# Some conformance tests against nats-server and this broker: `just compare TestLeaf_Deny`
compare TESTS *OLDER: nats-server
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build --locked
    brokers=()
    for version in {{ OLDER }}; do
        just nats-server "$version"
        brokers+=("nats=.tools/$version/nats-server")
    done
    scripts/compare-brokers.sh "{{ TESTS }}" ${brokers[@]+"${brokers[@]}"} \
        nats=.tools/nats-server tedge-broker=target/debug/tedge-broker

# From its tagged module. Without a version it is the one that the tests are for
# Installs a nats-server into .tools
nats-server VERSION="":
    #!/usr/bin/env bash
    set -euo pipefail
    pinned=$(cat tests/nats-server-version)
    version="{{ VERSION }}"
    version=${version:-$pinned}
    if [ ! -x ".tools/$version/nats-server" ]; then
        GOBIN="$PWD/.tools/$version" go install "github.com/nats-io/nats-server/v2@$version"
    fi
    ln -sfn "$pinned/nats-server" .tools/nats-server

# With a file at the end, such as `parser.go`, it shows the change itself
# What changed in the source of nats-server: `just upstream-diff v2.15.3 v2.15.4`
upstream-diff OLD NEW *FILE:
    scripts/upstream-diff.sh {{ OLD }} {{ NEW }} {{ FILE }}

# Whether docs/upstream.md has a decision for every entry of a release; `--list` numbers them
upstream-check VERSION *ARGS:
    scripts/check-upstream.py {{ VERSION }} {{ ARGS }}

# Tests that vanished or are skipped, compared with main
guards BASE="origin/main":
    scripts/check-guards.py {{ BASE }}

# Rust version, dependencies and targets against those of thin-edge.io (needs the network)
alignment *ARGS:
    scripts/check-alignment.py {{ ARGS }}

# Release builds: `just release aarch64-unknown-linux-musl`; `--list` shows the targets
release +TARGETS:
    scripts/build-release.sh {{ TARGETS }}

# The size of the program against its limit
size:
    scripts/build-release.sh x86_64-unknown-linux-musl
    scripts/check-size.sh target/x86_64-unknown-linux-musl/release/tedge-broker

# Too much to queue for a virtual board with 33 MiB of memory
small-device:
    scripts/build-release.sh armv7-unknown-linux-musleabihf
    tests/bench/vdevice.sh target/armv7-unknown-linux-musleabihf/release/tedge-broker

# Licenses and security advisories of the dependencies
dependencies:
    cargo deny check

# One fuzz target for some seconds: `just fuzz session 60`
fuzz TARGET SECONDS="60":
    cp Cargo.lock fuzz/
    cd fuzz && mkdir -p corpus/{{ TARGET }} && cargo +nightly fuzz run {{ TARGET }} corpus/{{ TARGET }} seeds/{{ TARGET }} -- -max_total_time={{ SECONDS }} -malloc_limit_mb=256 -rss_limit_mb=2048 -timeout=20
