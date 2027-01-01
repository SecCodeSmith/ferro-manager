#!/usr/bin/env bash
# Installs the packages on fresh systems, starts the apps and removes everything again.
#
#   scripts/ci/test-packages.sh FOLDER [IMAGE...]
#
# Needs Docker. DOCKER_OPTIONS go to every container.
set -euo pipefail
folder=$(cd "$1" && pwd)
shift
images=("$@")
[ "${#images[@]}" -gt 0 ] || images=(ubuntu:24.04 debian:13 fedora:latest)

# shellcheck disable=SC2016
test_packages='
set -eu
if command -v apt-get >/dev/null; then
    kind=deb
    apt-get update -qq
    # The images leave out all documents to stay small.
    rm -f /etc/dpkg/dpkg.cfg.d/excludes
    add() { DEBIAN_FRONTEND=noninteractive apt-get install -qq --yes --no-install-recommends "$1"; }
    remove() { apt-get remove -qq --yes "$1"; }
else
    kind=rpm
    add() { dnf install --quiet --assumeyes --setopt=install_weak_deps=False --setopt=tsflags= --allowerasing --nogpgcheck "$1"; }
    remove() { dnf remove --quiet --assumeyes "$1"; }
fi
add /packages/ferro-console[-_][0-9]*.$kind
ferro-console --version
fe --version
! command -v ferro
! command -v fe-ui
# The package with the other app can be next to it.
add /packages/ferro-ui[-_][0-9]*.$kind
ferro --help | grep -- --connect
fe-ui --version
ferro-console --version
test -s /usr/share/applications/io.github.seccodesmith.Ferro.desktop
# The package with both apps takes the place of the small ones.
add /packages/ferro[-_][0-9]*.$kind
ferro --version
ferro-console --version
fe --version
fe-ui --version
! ldd /usr/bin/ferro /usr/bin/ferro-console | grep "not found"
test -s /usr/share/applications/io.github.seccodesmith.Ferro.desktop
test -s /usr/share/doc/ferro/LICENSES-OF-LIBRARIES.txt
! test -e /usr/share/doc/ferro-ui/LICENSES-OF-LIBRARIES.txt
remove ferro
! test -e /usr/bin/ferro
! test -e /usr/bin/ferro-console
! test -L /usr/bin/fe
! test -L /usr/bin/fe-ui
'
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
jobs=()
for image in "${images[@]}"; do
    # shellcheck disable=SC2086
    docker run --rm ${DOCKER_OPTIONS:-} -v "$folder:/packages:ro" "$image" sh -c "$test_packages" \
        >"$logs/${image//[:\/]/-}" 2>&1 & jobs+=($!)
done
failed=0
for index in "${!images[@]}"; do
    if wait "${jobs[$index]}"; then echo "${images[$index]}: installed, started and removed"; else
        failed=1
        echo "FAILED on ${images[$index]}"
        cat "$logs/${images[$index]//[:\/]/-}"
    fi
done
exit "$failed"
