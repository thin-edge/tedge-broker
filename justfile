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

# The conformance suite against this broker. GO_TEST_FLAGS="-run TestMQTT5_" for a part,
# and BROKER_NATS_BIN for the leaf node tests if nats-server is not in the PATH
conformance:
    cargo build --locked
    tests/conformance/run.sh tedge-broker target/debug/tedge-broker

# The same against a reference: `just reference nats /path/to/nats-server`, or mosquitto
reference KIND BINARY:
    tests/conformance/run.sh {{ KIND }} {{ BINARY }}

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
