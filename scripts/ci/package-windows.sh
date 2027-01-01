#!/usr/bin/env bash
# Builds both apps for Windows and packs them for a release.
#
#   scripts/ci/package-windows.sh programs VERSION FOLDER    on Windows, in Git Bash
#   scripts/ci/package-windows.sh installer VERSION FOLDER   on Linux, with the package nsis
#
# The first step writes the .zip with only the app for the terminal, and the folder "program" with
# everything that the installer puts on the computer. The second step makes the installer from it.
#
# The first step works on Linux too, with the package gcc-mingw-w64-x86-64, to try the installer in
# Wine. These variables are for that:
#   FERRO_RUN=wine          how to start the programs to see their version
#   FERRO_PROGRAMS=FOLDER   take ferro.exe and ferro-console.exe from there and do not build them
set -euo pipefail
cd "$(dirname "$0")/../.."
step=$1 version=$2
mkdir -p "$3"
out=$(cd "$3" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "$version is no version" >&2; exit 1; }

# The same path for bash and for programs of Windows.
portable() { if command -v cygpath >/dev/null; then cygpath --mixed --absolute "$1"; else realpath "$1"; fi; }

make_programs() {
    local python=python3 target=x86_64-pc-windows-gnu folder gtk program
    if [ "${OS:-}" = Windows_NT ]; then
        python=python target=x86_64-pc-windows-msvc
        # The Perl of Git Bash cannot build OpenSSL.
        export OPENSSL_SRC_PERL=${OPENSSL_SRC_PERL:-C:/Strawberry/perl/bin/perl.exe}
    fi
    export PYTHONUTF8=1
    gtk=${FERRO_GTK:-target/gtk-windows}
    "$python" scripts/ci/gtk-windows.py get "$gtk"
    gtk=$(portable "$gtk")
    folder=${FERRO_PROGRAMS:-}
    if [ -z "$folder" ]; then
        folder=${CARGO_TARGET_DIR:-target}/$target/release
        # The libraries of GTK are only for the desktop app.
        export LIBZ_SYS_STATIC=1
        build_app ferro-console ferro-console "Ferro in the terminal"
        export PKG_CONFIG_PATH=$gtk/lib/pkgconfig
        if [ "$target" = x86_64-pc-windows-msvc ]; then export PKG_CONFIG=$gtk/bin/pkg-config.exe
        else export PKG_CONFIG_LIBDIR=$PKG_CONFIG_PATH PKG_CONFIG_ALLOW_CROSS=1; fi
        build_app ferro-desktop ferro "Ferro"
    fi

    program=$out/program
    [ ! -e "$program" ] || { echo "$program exists already" >&2; exit 1; }
    mkdir -p "$program/bin" "$work/console"
    cp "$folder/ferro.exe" "$program/"
    cp "$folder/ferro-console.exe" "$program/bin/"
    cp "$folder/ferro-console.exe" "$work/console/"
    documents "$program" ferro-desktop ferro-console
    documents "$work/console" ferro-console
    "$python" scripts/ci/gtk-windows.py check "$program/bin/ferro-console.exe"
    "$python" scripts/ci/gtk-windows.py bundle "$gtk" "$program"

    # The version inside the apps has to be the one on the packages.
    for app in "$program/ferro.exe" "$program/bin/ferro-console.exe"; do
        # shellcheck disable=SC2086
        ${FERRO_RUN:-} "$app" --version | grep -F "Ferro $version," >/dev/null ||
            { echo "$app has another version" >&2; exit 1; }
    done
    "$python" - "$work/console" "$out/ferro-console-$version-x86_64-windows" <<'PYTHON'
import sys, zipfile
from pathlib import Path
folder, target = Path(sys.argv[1]), Path(sys.argv[2])
with zipfile.ZipFile(f"{target}.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
    for file in sorted(folder.iterdir()):
        archive.write(file, f"{target.name}/{file.name}")
PYTHON
}

documents() { # folder, then crates
    local folder=$1; shift
    cp LICENSE README.md RELEASE-NOTES.md "$folder/"
    "$python" scripts/ci/licences.py --target "$target" "$@" >"$folder/LICENSES-OF-LIBRARIES.txt"
}

build_app() { # crate, program, what it is
    local resource=$work/$2-resource.rc compiler linked
    {
        echo "#define FERRO_NUMBER ${version//./,},0"
        echo "#define FERRO_VERSION \"$version\""
        echo "#define FERRO_FILE \"$2.exe\""
        echo "#define FERRO_ABOUT \"$3\""
        echo '#include "ferro.rc"'
    } >"$resource"
    # The icon and the version go in while linking, so that the crates need no build script.
    if [ "$target" = x86_64-pc-windows-msvc ]; then
        compiler=$(find "/c/Program Files (x86)/Windows Kits/10/bin" -path '*/x64/rc.exe' | sort -V | tail -1)
        [ -n "$compiler" ] || { echo "rc.exe of the Windows SDK was not found" >&2; exit 1; }
        linked=$work/$2.res
        # Git Bash would read the options as paths.
        MSYS2_ARG_CONV_EXCL='*' "$compiler" /nologo /i "$(portable packaging)" \
            /fo "$(portable "$work")/$2.res" "$(portable "$resource")"
    else
        linked=$work/$2.o
        x86_64-w64-mingw32-windres --include-dir packaging "$resource" "$linked"
    fi
    cargo rustc --release --locked --target "$target" -p "$1" --bin "$2" -- \
        -C "link-arg=$(portable "$linked")"
}

make_installer() {
    local program=$out/program
    [ -f "$program/ferro.exe" ]
    python3 - "$program" >"$work/files.nsh" <<'PYTHON'
import sys
from pathlib import Path
program = Path(sys.argv[1])
files = sorted(path.relative_to(program) for path in program.rglob("*") if path.is_file())
folders = sorted({folder for file in files for folder in file.parents}, key=lambda path: path.parts)
def windows(path):
    text = str(path).replace("/", "\\")
    if not all(c.isalnum() or c in "\\._- " for c in text):
        sys.exit(f"{path} has signs that NSIS could read in another way")
    return "$INSTDIR" if text == "." else "$INSTDIR\\" + text
print(f"!define INSTALLED_KILOBYTES {sum((program / file).stat().st_size for file in files) // 1024}")
print("!macro InstallFiles")
for folder in folders:
    print(f'  SetOutPath "{windows(folder)}"')
    for file in files:
        if file.parent == folder:
            print(f'  File "{program / file}"')
print("!macroend\n!macro RemoveFiles")
for file in files:
    print(f'  Delete "{windows(file)}"')
for folder in reversed(folders[1:]):
    print(f'  RMDir "{windows(folder)}"')
print("!macroend\n!macro FindOtherFiles")
for file in [*files, Path("uninstall.exe")]:
    print(f'  IfFileExists "{windows(file)}" 0 +2\n    StrCpy $R1 "{windows(file)[9:]}"')
print("!macroend")
PYTHON
    (cd packaging && makensis -V2 -WX "-DVERSION=$version" "-DPROGRAM=$program" \
        "-DFILES=$work/files.nsh" "-DTARGET=$out/ferro-$version-x86_64-setup.exe" ferro.nsi)
}

case $step in
    programs) make_programs ;;
    installer) make_installer ;;
    *) sed -n '2,/^set/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 1 ;;
esac
