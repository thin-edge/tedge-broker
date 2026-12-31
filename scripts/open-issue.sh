#!/usr/bin/env bash
# Opens an issue, unless one with the same title is open: then it adds a comment.
#
#   scripts/open-issue.sh <title> <file with the text>
#
# Needs GH_TOKEN and GH_REPO. The label "agent", which lets an agent start, is left to the
# maintainers.
set -euo pipefail
title=$1 text=$2
number=$(gh issue list --state open --limit 200 --json number,title \
    | jq -r --arg title "$title" 'map(select(.title == $title)) | .[0].number // empty')
if [ -n "$number" ]; then
    gh issue comment "$number" --body-file "$text"
else
    gh issue create --title "$title" --body-file "$text"
fi
