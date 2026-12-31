#!/usr/bin/env bash
# Runs the broker in a container of another system or architecture, and puts load on it
# with the smoke test (tests/bench/cmd/smoke), built for this machine.
#
#   scripts/run-in-container.sh <platform> <image> <tedge-broker> <smoke>
#
# for example linux/arm/v7 debian:buster target/armv7-.../release/tedge-broker ./smoke
set -euo pipefail
[ $# = 4 ] || { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
platform=$1 image=$2 binary=$(realpath "$3") smoke=$(realpath "$4")
port=${PORT:-21883}

work=$(mktemp -d)
container=
finish() {
    [ -z "$container" ] || docker rm -f "$container" > /dev/null
    rm -rf "$work"
}
trap finish EXIT
cat > "$work/broker.conf" <<EOF
listen: 0.0.0.0:4222
jetstream { store_dir: "/tmp/broker" }
mqtt { listen: 0.0.0.0:1883 }
EOF
container=$(docker run -d --platform "$platform" -p "127.0.0.1:$port:1883" \
    -v "$binary:/tedge-broker:ro" -v "$work/broker.conf:/broker.conf:ro" \
    "$image" /tedge-broker -c /broker.conf)
for _ in $(seq 30); do
    docker logs "$container" 2>&1 | grep -q "MQTT.*1883" && break
    [ "$(docker inspect -f '{{.State.Running}}' "$container")" = true ] || break
    sleep 1
done
status=0
"$smoke" -mqtt "127.0.0.1:$port" || status=$?
[ "$status" = 0 ] || docker logs "$container" 2>&1 | tail -n 30
docker stop -t 20 "$container" > /dev/null
code=$(docker inspect -f '{{.State.ExitCode}}' "$container")
[ "$code" = 0 ] || { echo "The broker ended with status $code" >&2; status=1; }
exit "$status"
