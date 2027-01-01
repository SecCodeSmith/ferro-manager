#!/usr/bin/env python3
"""GTK for the Windows app: gets the pinned build, and copies what ferro.exe needs from it.

  gtk-windows.py get FOLDER              download, check and unpack it, to build with
  gtk-windows.py bundle FOLDER PROGRAM   copy DLLs and icons next to PROGRAM/ferro.exe
  gtk-windows.py check FILE...           fail if a program needs more than Windows has

Runs on Windows and Linux. Needs nothing but Python.
"""

import hashlib
import os
import shutil
import struct
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

VERSION = "2026.12.0"
URL = f"https://github.com/wingtk/gvsbuild/releases/download/{VERSION}/GTK4_Gvsbuild_{VERSION}_x64.zip"
SHA256 = "f79c14dd320d1afd62baf2652d62ee96a589a418b43ed4f3772c70fc9df92610"
PACKAGING = Path(__file__).resolve().parent.parent.parent / "packaging"

# What Ferro and GTK's own windows show and GTK does not have inside already.
ICONS = [
    "audio-x-generic", "drive-optical", "drive-removable-media", "image-x-generic",
    "package-x-generic", "process-stop", "video-x-generic", "weather-clear-night",
]  # fmt: skip
SCHEMAS = "share/glib-2.0/schemas/gschemas.compiled"
# The runtime of Microsoft's compiler. GTK needs it, and a fresh Windows does not have it.
RUNTIME = ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll")
# In every Windows 10 and 11. The names with "api-ms-win-" are there too.
SYSTEM = set(
    "advapi32 bcrypt bcryptprimitives cfgmgr32 comctl32 comdlg32 crypt32 d3d11 d3d12 dcomp dnsapi"
    " dwmapi dwrite dxgi gdi32 hid imm32 iphlpapi kernel32 kernelbase msimg32 msvcrt ncrypt ntdll"
    " ole32 oleaut32 opengl32 propsys psapi rpcrt4 secur32 setupapi shcore shell32 shlwapi ucrtbase"
    " user32 userenv usp10 uxtheme version winmm winspool.drv ws2_32".split()
)


def find_imports(path):
    """The DLLs that a program or DLL loads, now or later, from the tables in its file."""
    data = Path(path).read_bytes()
    header = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[header : header + 4] != b"PE\0\0":
        sys.exit(f"{path} is no Windows program")
    count, optional_size = struct.unpack_from("<H12xH", data, header + 6)
    optional = header + 24
    if struct.unpack_from("<H", data, optional)[0] != 0x20B:
        sys.exit(f"{path} is not for 64-bit Windows")
    sections = [
        struct.unpack_from("<IIII", data, optional + optional_size + 40 * index + 8)
        for index in range(count)
    ]

    def place(address):
        for size, start, raw_size, raw in sections:
            if start <= address < start + max(size, raw_size):
                return address - start + raw
        sys.exit(f"{path} is damaged")

    names = []
    # The normal table, and the one for DLLs that are loaded when they are first used.
    for table, entry_size, name_at in ((1, 20, 12), (13, 32, 4)):
        address = struct.unpack_from("<I", data, optional + 112 + 8 * table)[0]
        position = place(address) if address else None
        while position is not None:
            name = struct.unpack_from("<I", data, position + name_at)[0]
            if name == 0:
                break
            start = place(name)
            names.append(data[start : data.index(b"\0", start)].decode("ascii"))
            position += entry_size
    return names


def is_system(name):
    name = name.lower()
    return name.startswith("api-ms-win-") or name.removesuffix(".dll") in SYSTEM


def check(files):
    bad = [f"{file} needs {name}" for file in files for name in find_imports(file) if not is_system(name)]
    if bad:
        sys.exit("\n".join(bad))


def get(folder):
    folder = Path(folder).resolve()
    stamp = folder / "version.txt"
    if stamp.is_file() and stamp.read_text() == SHA256:
        return
    if folder.exists():
        sys.exit(f"{folder} is not complete or something else. Delete it and try again")
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent) as work:
        archive = Path(work) / "gtk.zip"
        digest = hashlib.sha256()
        with urllib.request.urlopen(URL, timeout=60) as source, archive.open("wb") as target:
            while block := source.read(1 << 20):
                digest.update(block)
                target.write(block)
        if digest.hexdigest() != SHA256:
            sys.exit(f"{URL} has the wrong checksum {digest.hexdigest()}")
        with zipfile.ZipFile(archive) as content:
            for name in content.namelist():
                top, kind = name.split("/")[0], Path(name).suffix
                if (top in ("bin", "lib") and kind in (".dll", ".exe", ".lib", ".pc")) or top == "share":
                    content.extract(name, folder)
    # The files for pkg-config have the folder of the computer that built GTK.
    for file in (folder / "lib/pkgconfig").glob("*.pc"):
        lines = file.read_text(encoding="utf-8").splitlines()
        lines = [f"prefix={folder.as_posix()}" if line.startswith("prefix=") else line for line in lines]
        file.write_text("\n".join(lines) + "\n", encoding="utf-8")
    stamp.write_text(SHA256)


def find_runtime():
    """The folder of Microsoft's runtime in Visual Studio. Microsoft allows to pass it on."""
    if given := os.environ.get("FERRO_VC_RUNTIME"):
        return Path(given)
    for programs in (os.environ.get("ProgramFiles"), os.environ.get("ProgramFiles(x86)")):
        if programs:
            pattern = "Microsoft Visual Studio/*/*/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT"
            found = [folder for folder in Path(programs).glob(pattern) if (folder / RUNTIME[0]).is_file()]
            if found:
                return max(found, key=lambda folder: [int(n) for n in folder.parts[-3].split(".") if n.isdigit()])
    return None


def read_libraries():
    """The lines of gtk-windows.txt: files, name, licence, source and licence texts."""
    for line in (PACKAGING / "gtk-windows.txt").read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            files, name, licence, source, texts = (part.strip() for part in line.split(" | "))
            yield files.split(", "), name, licence, source, texts.split(", ")


def bundle(gtk, program):
    gtk, program = Path(gtk), Path(program)
    used, runtime = set(), set()
    queue = [program / "ferro.exe"]
    while queue:
        for name in find_imports(queue.pop()):
            if name.lower() in RUNTIME:
                runtime.add(name.lower())
            elif (gtk / "bin" / name).is_file():
                if name not in used:
                    used.add(name)
                    queue.append(Path(shutil.copy(gtk / "bin" / name, program)))
            elif not is_system(name):
                sys.exit(f"{name} is neither in GTK nor in Windows")

    known = {file for files, *_ in read_libraries() for file in files} - {"-"}
    if missing := used - known:
        sys.exit(f"packaging/gtk-windows.txt says nothing about {', '.join(sorted(missing))}")
    if unused := known - used:
        sys.exit(f"packaging/gtk-windows.txt has files that are not used: {', '.join(sorted(unused))}")

    source = find_runtime()
    if source:
        for name in runtime:
            shutil.copy(source / name, program / name)
    elif os.name == "nt":
        sys.exit("The runtime of Visual Studio was not found")
    else:
        print("WARNING: without the runtime of Microsoft, so only to try it in Wine", file=sys.stderr)

    schemas = program / SCHEMAS
    schemas.parent.mkdir(parents=True)
    shutil.copy(gtk / SCHEMAS, schemas)
    theme = Path("share/icons/Adwaita")
    (program / theme).mkdir(parents=True)
    shutil.copy(gtk / theme / "index.theme", program / theme)
    for icon in ICONS:
        found = list((gtk / theme / "symbolic").glob(f"*/{icon}-symbolic.svg"))
        if len(found) != 1:
            sys.exit(f"the icon {icon} is missing")
        target = program / found[0].relative_to(gtk)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(found[0], target)

    write_licences(gtk, program / "LICENSES-OF-GTK.txt", bool(source))


def write_licences(gtk, target, with_runtime):
    texts = {}
    lines = [
        "The desktop app of Ferro uses GTK and these libraries. Thank you to everyone who works on them.",
        "They are separate files that you may replace with your own version. Ferro did not change them.",
        f"They were built by https://github.com/wingtk/gvsbuild, release {VERSION}, which also has the",
        "scripts and changes for the build.",
    ]
    for files, name, licence, source, paths in read_libraries():
        lines += ["", name, f"  licence: {licence}", f"  source:  {source}"]
        if files != ["-"]:
            lines.append(f"  files:   {', '.join(files)}")
        for path in paths:
            file = PACKAGING / path[2:] if path.startswith("@/") else gtk / "share" / path
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(name)
    if with_runtime:
        lines += [
            "", "Microsoft Visual C++ Runtime (vcruntime140.dll, vcruntime140_1.dll)",
            "  Copyright Microsoft Corporation. Not open source. Microsoft allows to pass it on with apps:",
            "  https://learn.microsoft.com/visualstudio/releases/2022/redistribution",
        ]  # fmt: skip
    for text, names in texts.items():
        lines += ["", "=" * 80, ", ".join(names), "=" * 80, "", text]
    target.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main():
    match sys.argv[1:]:
        case ["get", folder]:
            get(folder)
        case ["bundle", gtk, program]:
            bundle(gtk, program)
        case ["check", *files] if files:
            check(files)
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
