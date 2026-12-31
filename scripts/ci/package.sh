#!/usr/bin/env bash
# Builds both apps and packs them for a release.
#
#   scripts/ci/package.sh VERSION FOLDER
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)

cargo build --release --locked -p ferro-desktop -p ferro-console
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

pack() { # crate binary
    # The version inside the app has to be the one on the archive.
    "target/release/$2" --version | grep -F "Ferro $version," >/dev/null || { echo "$2 has another version" >&2; exit 1; }
    local name=$2-$version-x86_64-linux
    mkdir "$work/$name"
    install -m 755 "target/release/$2" "$work/$name/"
    install -m 644 LICENSE README.md RELEASE-NOTES.md "$work/$name/"
    scripts/ci/licences.py "$1" >"$work/$name/LICENSES-OF-LIBRARIES.txt"
    tar -C "$work" --owner=0 --group=0 --numeric-owner -czf "$out/$name.tar.gz" "$name"
}
pack ferro-desktop ferro
pack ferro-console ferro-console
(cd "$out" && sha256sum ./*.tar.gz | sed 's|\./||' >SHA256SUMS && cat SHA256SUMS)
