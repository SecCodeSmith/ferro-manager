#!/usr/bin/env bash
# Builds both apps and packs them for a release: as .deb, .rpm and .tar.xz.
#
#   scripts/ci/package.sh VERSION FOLDER
#
# "ferro" holds both apps. "ferro-ui" holds only the one for the desktop, and "ferro-console" only
# the one for the terminal, for computers without a desktop. Needs dpkg-dev and rpm.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
id=io.github.seccodesmith.Ferro
url=https://github.com/SecCodeSmith/ferro-manager
maintainer="SecCodeSmith <65301188+SecCodeSmith@users.noreply.github.com>"

cargo build --release --locked -p ferro-desktop -p ferro-console
# The version inside the apps has to be the one on the packages.
for app in ferro ferro-console; do
    "target/release/$app" --version | grep -F "Ferro $version," >/dev/null ||
        { echo "$app has another version" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

documents() { # folder, then crates
    local folder=$1; shift
    install -D -m 644 -t "$folder" LICENSE README.md RELEASE-NOTES.md
    scripts/ci/licences.py "$@" >"$folder/LICENSES-OF-LIBRARIES.txt"
    chmod 644 "$folder/LICENSES-OF-LIBRARIES.txt"
}

# The filter for programs makes a download 6 % smaller. Everything that reads .xz knows it.
compress() {
    xz --x86 --lzma2=preset=9e
}

# The short commands: "fe" for the terminal and "fe-ui" for the desktop.
add_short_names() { # folder, apps
    for app in $2; do
        case $app in
            ferro-console) ln -s ferro-console "$1/fe" ;;
            ferro) ln -s ferro "$1/fe-ui" ;;
        esac
    done
}

pack_archive() { # name, apps
    local folder="$work/$1-$version-x86_64-linux"
    cp -r "$work/documents/$1" "$folder"
    for app in $2; do install -m 755 "target/release/$app" "$folder/"; done
    add_short_names "$folder" "$2"
    tar -C "$work" --owner=0 --group=0 --numeric-owner -c "${folder##*/}" |
        compress >"$out/${folder##*/}.tar.xz"
}

# What the packages put on the computer.
make_root() { # name, apps
    local root="$work/root/$1"
    for app in $2; do install -D -m 755 -t "$root/usr/bin" "target/release/$app"; done
    add_short_names "$root/usr/bin" "$2"
    install -d "$root/usr/share/doc/$1"
    install -m 644 -t "$root/usr/share/doc/$1" "$work/documents/$1"/*
    if [ "$1" != ferro-console ]; then
        install -D -m 644 -t "$root/usr/share/applications" "packaging/$id.desktop"
        install -D -m 644 -t "$root/usr/share/icons/hicolor/scalable/apps" "packaging/$id.svg"
    fi
}

pack_deb() { # name, other packages, summary, description
    local root="$work/deb/$1" needs
    mkdir -p "$work/deb" "$work/needs/debian"
    cp -r "$work/root/$1" "$root"
    mv "$root/usr/share/doc/$1/LICENSE" "$root/usr/share/doc/$1/copyright"
    : >"$work/needs/debian/control"
    needs=$(cd "$work/needs" && dpkg-shlibdeps -O "$root"/usr/bin/* | sed -n 's/^shlibs:Depends=//p')
    [ -n "$needs" ]
    mkdir "$root/DEBIAN"
    cat >"$root/DEBIAN/control" <<CONTROL
Package: $1
Version: $version
Architecture: amd64
Maintainer: $maintainer
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $needs
Conflicts: $2
Replaces: $2
Section: utils
Priority: optional
Homepage: $url
Description: $3
 $4
CONTROL
    # dpkg-deb cannot compress with a filter, so the part with the files is packed again.
    local deb="$out/$1_${version}_amd64.deb" parts="$work/parts/$1"
    dpkg-deb --root-owner-group -Zxz -z0 --build "$root" "$deb" >/dev/null
    mkdir -p "$parts"
    (cd "$parts" && ar x "$deb" && xz -dc data.tar.xz | compress >small && mv small data.tar.xz &&
        rm "$deb" && ar rcD "$deb" debian-binary control.tar.xz data.tar.xz)
}

pack_rpm() { # name, other packages, summary, description
    cat >"$work/$1.spec" <<SPEC
%global _build_id_links none
%global __os_install_post %{nil}
%global debug_package %{nil}
Name: $1
Version: $version
Release: 1
Summary: $3
License: MIT
URL: $url
Conflicts: $2
%description
$4
%install
cp -r "$work/root/$1/." "%{buildroot}"
%files
%defattr(-,root,root)
$(cd "$work/root/$1" && find . ! -type d -printf '/%P\n')
SPEC
    rpmbuild -bb --quiet --target x86_64 --define "_topdir $work/rpm" --define "_rpmdir $out" \
        --define "_rpmfilename $1-$version-1.x86_64.rpm" --define "_binary_payload w9.xzdio" \
        "$work/$1.spec"
    scripts/ci/pack-rpm-again.py "$out/$1-$version-1.x86_64.rpm"
    rpm -K --nosignature "$out/$1-$version-1.x86_64.rpm" >/dev/null
}

mkdir "$work/documents"
documents "$work/documents/ferro" ferro-desktop ferro-console
documents "$work/documents/ferro-ui" ferro-desktop
documents "$work/documents/ferro-console" ferro-console
about="Ferro works with files in two panels, here and on servers over SSH."
while IFS='|' read -r name apps other summary more; do
    pack_archive "$name" "$apps"
    make_root "$name" "$apps"
    pack_deb "$name" "$other" "$summary" "$about $more"
    pack_rpm "$name" "$other" "$summary" "$about $more"
done <<'PACKAGES'
ferro|ferro ferro-console|ferro-ui, ferro-console|Light two-panel file manager|This package has the app for the desktop and the one for the terminal.
ferro-ui|ferro|ferro|Light two-panel file manager for the desktop|This package has only the app for the desktop.
ferro-console|ferro-console|ferro|Light two-panel file manager for the terminal|This package has only the app for the terminal.
PACKAGES
# One app alone stays a small download.
for package in "$out"/ferro-{ui,console}[-_]"$version"*; do
    size=$(stat -c %s "$package")
    [ "$size" -lt 1000000 ] || { echo "${package##*/} has $size bytes, and 1 MB is the limit" >&2; exit 1; }
done
# For computers where Ferro cannot find VS Code.
target/release/ferro-console --vscode-extension >"$out/ferro-vscode-$version.vsix"
(cd "$out" && sha256sum -- *.tar.xz *.deb *.rpm *.vsix >SHA256SUMS && cat SHA256SUMS)
