#!/bin/sh
# Runs some conformance tests against several brokers and shows how each did, with the
# messages of those that failed. Exits with 0 also then: it is for looking.
#
#   scripts/compare-brokers.sh <regular expression> <kind>=<program>...
#
#   scripts/compare-brokers.sh TestLeaf_Deny nats=.tools/nats-server tedge-broker=target/debug/tedge-broker
set -eu

if [ $# -lt 2 ]; then
    sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
fi
tests=$1
shift
root=$(pwd)

for broker in "$@"; do
    kind=${broker%%=*}
    program=${broker#*=}
    case $program in /*) ;; *) program=$root/$program ;; esac
    echo "== $kind: $("$program" --version 2>&1 | head -n 1)"
    # One after the other: some tests measure time
    (cd tests/conformance && BROKER_KIND=$kind BROKER_BIN=$program BROKER_NATS_BIN=$root/.tools/nats-server \
        go test -count=1 -v -timeout "${GO_TEST_TIMEOUT:-5m}" -run "$tests" . 2>&1) |
        grep -vE '^=== |^PASS$|^FAIL$|^FAIL	|^ok ' || true
done
