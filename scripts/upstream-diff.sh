#!/bin/sh
# What changed in the source of nats-server between two versions, without its tests.
#
#   scripts/upstream-diff.sh v2.15.3 v2.15.4             the files, the largest change first
#   scripts/upstream-diff.sh v2.15.3 v2.15.4 parser.go   the change of one file in server/
set -eu

if [ $# -lt 2 ]; then
    sed -n '2,5p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
fi

source_of() {
    # Outside of any module, so that no go.mod decides about the version
    (cd / && go mod download -json "github.com/nats-io/nats-server/v2@$1") | sed -n 's/^[[:space:]]*"Dir": "\(.*\)",*$/\1/p'
}

old=$(source_of "$1")
new=$(source_of "$2")
if [ -z "$old" ] || [ -z "$new" ]; then
    echo "cannot download nats-server $1 or $2" >&2
    exit 1
fi

if [ $# -gt 2 ]; then
    # diff ends with 1 if there is a difference
    diff -uN "$old/server/$3" "$new/server/$3" || [ $? -eq 1 ]
    exit
fi
echo "old: $old/server"
echo "new: $new/server"
{ diff -ruN -x '*_test.go' "$old/server" "$new/server" || [ $? -eq 1 ]; } | awk -v new="$new/server/" '
    /^\+\+\+ / { file = $2; sub("^" new, "", file); next }
    /^--- / { next }
    /^[+-]/ { lines[file]++ }
    END { for (file in lines) printf "%6d  %s\n", lines[file], file }' | sort -rn
