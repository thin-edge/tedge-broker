#!/usr/bin/env bash
# Checks that the library leaves the program that embeds it in charge: only
# src/main.rs may end the process, handle signals, log to the terminal, or set the
# logger, the allocator or environment variables. And the library alone must not need
# what only the program uses.
#
#   scripts/check-embeddable.sh
set -euo pipefail
cd "$(dirname "$0")/.."
status=0

own='process::exit|process::abort|signal::|set_global_default|global_allocator|set_hook|set_var\(|env::args|\bprintln!|\bdbg!|install_default\('
if grep -rnE "$own" src --include='*.rs' --exclude=main.rs; then
    echo "Only src/main.rs may do this: the library runs in the process of others" >&2
    status=1
fi

crates=$(cargo tree --locked --no-default-features --edges normal --prefix none --format '{p} {f}')
for crate in clap tracing-subscriber cap; do
    if grep -q "^$crate v" <<< "$crates"; then
        echo "The library needs $crate, which is for the program alone (feature cli)" >&2
        status=1
    fi
done
if grep -E '^tokio v' <<< "$crates" | grep -q signal; then
    echo "The library enables the signals of tokio, which are for the program alone" >&2
    status=1
fi
[ "$status" = 0 ] && echo "The library can be embedded"
exit "$status"
