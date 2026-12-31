#!/usr/bin/env bash
# Builds the broker as it is released: static, for Linux with musl.
#
#   scripts/build-release.sh <target>...
#
# for example x86_64-unknown-linux-musl, aarch64-unknown-linux-musl or
# armv7-unknown-linux-musleabihf. Needs cargo-zigbuild and zig. The result is
# target/<target>/release/tedge-broker.
set -euo pipefail

[ $# -gt 0 ] || { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
cd "$(dirname "$0")/.."
for target in "$@"; do
    # The musl of Rust: the malloc of zig keeps more memory
    musl=$(rustc --print target-libdir --target "$target")/self-contained/libc.a
    [ -f "$musl" ] || { echo "run: rustup target add $target" >&2; exit 1; }
    name=$(echo "$target" | tr '[:lower:]-' '[:upper:]_')
    env "CARGO_TARGET_${name}_RUSTFLAGS=-Clink-arg=$musl" \
        cargo zigbuild --locked --release --target "$target" --bin tedge-broker
    ls -l "${CARGO_TARGET_DIR:-target}/$target/release/tedge-broker"
done
