#!/usr/bin/env bash
# Every scenario that can be tested without a window needs a test that quotes its name.
set -euo pipefail
cd "$(dirname "$0")/.."
missing=0 count=0
while IFS= read -r name; do
    count=$((count + 1))
    grep -rqE "Scenario: $(sed 's/[.[\*^$()+?{|]/\\&/g' <<<"$name")( |\$)" crates/ferro-core/tests \
        crates/ferro-remote crates/ferro-bridge crates/ferro-common crates/ferro-console crates/ferro-desktop/src ||
        { echo "no test for: $name"; missing=1; }
done < <(find openspec -path '*/specs/*' \( -path '*file-transfer*' -o -path '*file-deletion*' \
    -o -path '*job-control*' -o -path '*job-journal*' \
    -o -path '*server-*' -o -path '*ssh-keys*' -o -path '*/settings/*' -o -path '*/command-running/*' -o -path '*/key-bindings/*' -o -path '*/start-arguments/*' -o -path '*/item-names/*' -o -path '*/view-and-edit/*' \
    -o -path '*/find-files/*' -o -path '*/folder-size/*' -o -path '*/item-selection/*' -o -path '*/name-jump/*' \
    -o -path '*/permissions/*' -o -path '*/links/*' -o -path '*/archives/*' -o -path '*/favourites/*' \
    -o -path '*/name-completion/*' -o -path '*/rename-many/*' -o -path '*/specs/console-app/*' \) -name spec.md -exec \
    sed -n 's/^#### Scenario: //p' {} + | sort -u)
[ "$count" -gt 0 ] || { echo "no scenarios found"; exit 1; }
[ "$missing" = 0 ] && echo "$count scenario names, each with a test"
exit "$missing"
