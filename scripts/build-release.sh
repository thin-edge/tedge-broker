#!/usr/bin/env bash
# Builds the broker as it is released, for the same targets as thin-edge.io.
#
#   scripts/build-release.sh <target>...
#   scripts/build-release.sh --list        # the targets, one per line
#
# Linux needs cargo-zigbuild and zig: with musl, the program is static; with glibc, it
# runs with 2.17 and later (2.27 on riscv64). macOS can be built on macOS, and with zig on
# Linux. The result is target/<target>/release/tedge-broker.
set -euo pipefail

TARGETS="
x86_64-unknown-linux-musl         x86_64-unknown-linux-gnu
aarch64-unknown-linux-musl        aarch64-unknown-linux-gnu
armv7-unknown-linux-musleabihf    armv7-unknown-linux-gnueabihf
arm-unknown-linux-musleabihf      arm-unknown-linux-gnueabihf
arm-unknown-linux-musleabi        arm-unknown-linux-gnueabi
i686-unknown-linux-musl           i686-unknown-linux-gnu
riscv64gc-unknown-linux-musl      riscv64gc-unknown-linux-gnu
aarch64-apple-darwin
x86_64-apple-darwin
"
GLIBC_VERSION=${GLIBC_VERSION:-2.17}
RISCV_GLIBC_VERSION=${RISCV_GLIBC_VERSION:-2.27}

[ $# -gt 0 ] || { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
if [ "$1" = --list ]; then
    # shellcheck disable=SC2086 # one word for each target
    printf '%s\n' $TARGETS
    exit
fi

cd "$(dirname "$0")/.."
for target in "$@"; do
    grep -qw -- "$target" <<< "$TARGETS" || { echo "$target is not a target of the broker" >&2; exit 1; }
    rustup target add "$target"
    name=$(tr '[:lower:]-' '[:upper:]_' <<< "$target")
    options=(--locked --release --bin tedge-broker --target)
    case $target in
        *-musl*)
            # The musl of Rust: the malloc of zig keeps more memory
            musl=$(rustc --print target-libdir --target "$target")/self-contained/libc.a
            env "CARGO_TARGET_${name}_RUSTFLAGS=-Clink-arg=$musl" cargo zigbuild "${options[@]}" "$target"
            ;;
        riscv64gc-*-gnu) cargo zigbuild "${options[@]}" "$target.$RISCV_GLIBC_VERSION" ;;
        *-gnu*) cargo zigbuild "${options[@]}" "$target.$GLIBC_VERSION" ;;
        *-apple-darwin)
            if [ "$(uname -s)" = Darwin ]; then
                cargo build "${options[@]}" "$target"
            else
                # zig has no Apple frameworks: these stubs list the symbols that are used.
                # It also ignores the oldest macOS that rustc asks for
                env "CARGO_TARGET_${name}_RUSTFLAGS=-L framework=$PWD/scripts/macos-frameworks" \
                    "$(rustc --print deployment-target --target "$target")" \
                    cargo zigbuild "${options[@]}" "$target"
            fi
            ;;
        *) cargo build "${options[@]}" "$target" ;;
    esac
    ls -l "${CARGO_TARGET_DIR:-target}/$target/release/tedge-broker"
done
