#!/usr/bin/env bash
# Fails if the program, built with scripts/build-release.sh, is larger than allowed.
#
#   scripts/check-size.sh <binary> [limit in KiB]
#
# A device downloads and stores it: what makes it grow has to be worth that. Raising
# the limit is a decision of the maintainers, not part of another change.
set -euo pipefail

LIMIT_KIB=4700
binary=${1:?usage: check-size.sh <binary> [limit in KiB]}
limit=${2:-$LIMIT_KIB}
size=$(($(wc -c < "$binary") / 1024))
echo "$binary: $size KiB of $limit KiB"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    echo "Size of the program: $size KiB of $limit KiB" >> "$GITHUB_STEP_SUMMARY"
fi
[ "$size" -le "$limit" ] || { echo "The program is larger than allowed" >&2; exit 1; }
