#!/usr/bin/env bash
# Benchmark tedge-broker next to nats-server and mosquitto and write a
# Markdown table. Any broker can be left out by leaving its variable empty.
#
#   TEDGE_BROKER=../../target/release/tedge-broker NATS_SERVER=/path/to/nats-server \
#   MOSQUITTO=$(command -v mosquitto) ./run.sh [<output-dir>] [-- brokerbench flags]
#
# Writes <output-dir>/results.md and results.json (default: ./results).
# LABEL names the platform in the heading. Flags after -- go to brokerbench
# (go run . -h lists them), e.g. -- -runs 5 -only idle,conns
set -eu

cd "$(dirname "$0")"
out=results
if [ $# -gt 0 ] && [ "$1" != -- ]; then
    out=$1
    shift
fi
[ "${1:-}" = -- ] && shift

abs() { (cd "$(dirname "$1")" && echo "$(pwd)/$(basename "$1")"); }

set -- -out "$out" -label "${LABEL:-$(uname -sm)}" "$@"
if [ -n "${TEDGE_BROKER:-}" ]; then
    set -- "$@" -broker "tedge-broker=$(abs "$TEDGE_BROKER")"
fi
[ -z "${NATS_SERVER:-}" ] || set -- "$@" -broker "nats=$(abs "$NATS_SERVER")"
[ -z "${MOSQUITTO:-}" ] || set -- "$@" -broker "mosquitto=$(abs "$MOSQUITTO")"

# Enough descriptors for the held clients
ulimit -n 8192 2>/dev/null || ulimit -n 4096 2>/dev/null || true

if [ -n "${BROKERBENCH:-}" ]; then
    exec "$BROKERBENCH" "$@"
fi
go build -o "${TMPDIR:-/tmp}/brokerbench.$$" .
trap 'rm -f "${TMPDIR:-/tmp}/brokerbench.$$"' EXIT
"${TMPDIR:-/tmp}/brokerbench.$$" "$@"
