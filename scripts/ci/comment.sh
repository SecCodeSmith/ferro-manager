#!/usr/bin/env bash
# Writes one comment on a pull request and changes it the next time instead of adding another.
#
#   scripts/ci/comment.sh MARKER FILE [--only-change]
#
# Needs GH_TOKEN, GITHUB_REPOSITORY and PR. With --only-change it never adds a comment.
set -euo pipefail
marker="<!-- ferro-$1 -->" body=$(mktemp)
trap 'rm -f "$body"' EXIT
# GitHub takes 65,536 characters. An @ would call people, so it is made harmless.
{ echo "$marker"; head -c 60000 "$2" | iconv -c -f utf-8 -t utf-8 | sed 's/@/@\xe2\x80\x8b/g'; } >"$body"

id=$(gh api --paginate "repos/$GITHUB_REPOSITORY/issues/$PR/comments" \
    --jq ".[] | select(.user.type == \"Bot\" and (.body | startswith(\"$marker\"))) | .id" | sed -n 1p)
if [ -n "$id" ]; then
    gh api --method PATCH "repos/$GITHUB_REPOSITORY/issues/comments/$id" -F "body=@$body" --silent
elif [ "${3:-}" != --only-change ]; then
    gh api --method POST "repos/$GITHUB_REPOSITORY/issues/$PR/comments" -F "body=@$body" --silent
fi
