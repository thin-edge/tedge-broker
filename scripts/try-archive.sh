#!/usr/bin/env bash
# Unpacks an archive of a release for this machine, starts the broker in it with the
# configuration in it, and passes messages with the smoke test (tests/bench/cmd/smoke).
#
#   scripts/try-archive.sh <archive> <smoke>
#
# NATS_PORT and MQTT_PORT choose other ports than those of the configuration.
set -euo pipefail
[ $# = 2 ] || { sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
archive=$(realpath "$1") smoke=$(realpath "$2")
nats=${NATS_PORT:-14222} mqtt=${MQTT_PORT:-11883}

work=$(mktemp -d)
pid=
finish() {
    [ -z "$pid" ] || kill "$pid" 2> /dev/null || true
    rm -rf "$work"
}
trap finish EXIT
tar -xzf "$archive" -C "$work"
cd "$work/$(basename "$archive" .tar.gz)"
version=$(./tedge-broker --version)
echo "$version"
case $(basename "$archive") in
    "${version/ /-}"-*) ;;
    *) echo "The archive is not named after that version" >&2; exit 1 ;;
esac

./tedge-broker -c tedge-broker.conf --listen "$nats" --mqtt "$mqtt" 2> broker.log &
pid=$!
for _ in $(seq 30); do
    grep -q "Listening for MQTT.*:$mqtt" broker.log && break
    kill -0 "$pid" 2> /dev/null || break
    sleep 1
done
status=0
# If it did not start, something else may answer on this port: leave that alone
if grep -q "Listening for MQTT.*:$mqtt" broker.log; then
    "$smoke" -mqtt "127.0.0.1:$mqtt" || status=$?
    # A NATS client gets the INFO of the server first
    info=
    if exec 3<> "/dev/tcp/127.0.0.1/$nats"; then
        read -r -t 5 info <&3 || true
        exec 3>&-
    fi
    case $info in
        "INFO {"*) echo "NATS answers" ;;
        *) echo "NATS does not answer" >&2; status=1 ;;
    esac
else
    echo "The broker did not start to listen for MQTT" >&2
    status=1
fi
kill "$pid" 2> /dev/null || true
code=0
wait "$pid" || code=$?
pid=
[ "$code" = 0 ] || { echo "The broker ended with status $code" >&2; status=1; }
[ "$status" = 0 ] || tail -n 30 broker.log
exit "$status"
