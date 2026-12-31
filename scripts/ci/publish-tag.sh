#!/usr/bin/env bash
# Commits the raised version with its release notes, tags it and pushes both at once, or nothing.
#
#   scripts/ci/publish-tag.sh VERSION
#
# Safe to run again: if the tag is there already for this very commit, nothing happens.
set -euo pipefail
version=$1 tag=v$1 start=$(git rev-parse HEAD)
bot=(-c user.name=github-actions[bot] -c user.email=41898282+github-actions[bot]@users.noreply.github.com)

if git fetch --quiet --depth 2 origin "refs/tags/$tag:refs/tags/$tag" 2>/dev/null; then
    commit=$(git rev-parse "$tag^{commit}")
    if [ "$commit" = "$start" ] || [ "$(git rev-parse "$commit^")" = "$start" ]; then
        echo "$tag is there already"
        exit 0
    fi
    echo "$tag exists for another commit. Choose a larger step for the version." >&2
    exit 1
fi

git add Cargo.toml Cargo.lock RELEASE-NOTES.md
git diff --cached --quiet || git "${bot[@]}" commit --quiet -m "Release $version"
git "${bot[@]}" tag -a "$tag" -m "Ferro $version"
git push --atomic origin HEAD:refs/heads/main "refs/tags/$tag" || {
    echo "Nothing was pushed. Either main has new commits, then start the release again, or a rule" >&2
    echo "protects main, then allow GitHub Actions to pass it." >&2
    exit 1
}
