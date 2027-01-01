# Ferro

A light two-panel file manager for Linux and Windows, written in Rust. It has a desktop app (GTK 4) and a console app for the terminal. Both use a library that is built and tested not to lose files, even if it is killed in the middle of a job.

[![CI](https://github.com/SecCodeSmith/ferro-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/SecCodeSmith/ferro-manager/actions/workflows/ci.yml) [![Licence: MIT](https://img.shields.io/badge/licence-MIT-0f766e)](LICENSE)

![Ferro with two folders side by side](docs/ferro.png)

**Status:** first version, for testing with copies of your files. On servers nothing can be undone, and there is no trash.

## Screenshots

<table>
<tr>
<td width="50%"><a href="docs/menu.png"><img src="docs/menu.png" alt="The open Actions menu"></a><br><b>Menus.</b> F9 and one letter for each step, no mouse needed</td>
<td width="50%"><a href="docs/conflict.png"><img src="docs/conflict.png" alt="A question about two files with the same name"></a><br><b>Nothing is overwritten without a question</b></td>
</tr>
<tr>
<td width="50%"><a href="docs/server.png"><img src="docs/server.png" alt="A server in the right panel"></a><br><b>Servers.</b> Open them over SSH in either panel</td>
<td width="50%"><a href="docs/keys.png"><img src="docs/keys.png" alt="The window for changing keys"></a><br><b>Your own keys</b> for every command</td>
</tr>
<tr>
<td width="50%"><a href="docs/rename.png"><img src="docs/rename.png" alt="The form for a new name"></a><br><b>Rename and new folder,</b> with undo</td>
<td width="50%"><a href="docs/view.png"><img src="docs/view.png" alt="A text file in the viewer"></a><br><b>A look into a file</b> with F3</td>
</tr>
<tr>
<td width="50%"><a href="docs/server-delete.png"><img src="docs/server-delete.png" alt="The question before deleting on a server"></a><br><b>Move and delete on servers,</b> with the exact number first</td>
<td width="50%"><a href="docs/closing.png"><img src="docs/closing.png" alt="The question about an open file when Ferro closes"></a><br><b>Edit files on servers.</b> Ferro asks before it closes</td>
</tr>
<tr>
<td width="50%"><a href="docs/dark.png"><img src="docs/dark.png" alt="The desktop app in dark colours"></a><br><b>Dark colours</b></td>
<td width="50%"><a href="docs/console-menu.png"><img src="docs/console-menu.png" alt="The open Actions menu in the console app"></a><br><b>The same menus in the terminal</b></td>
</tr>
</table>

<table>
<tr>
<td width="50%"><a href="docs/vscode.png"><img src="docs/vscode.png" alt="A video of a server in VS Code"></a><br><b>Servers in VS Code</b> through the connection of Ferro</td>
<td width="50%"><a href="docs/picture.png"><img src="docs/picture.png" alt="A picture of a server in the desktop app"></a><br><b>Pictures on servers</b> with F3</td>
</tr>
</table>

The console app:

![Ferro in a terminal](docs/console.png)

## Install

Download a file from the [latest release](https://github.com/SecCodeSmith/ferro-manager/releases/latest). `ferro` has both apps, `ferro-ui` only the one for the desktop (Linux), `ferro-console` only the one for the terminal.

Ubuntu 24.04, Debian 13 or newer:

```bash
sudo apt install ./ferro_*_amd64.deb
```

Fedora. The package is not signed, so Fedora has to be told to accept it:

```bash
sudo dnf install --nogpgcheck ./ferro-*.x86_64.rpm
```

Other Linux systems: unpack the `.tar.xz` file and start `ferro` or `ferro-console` in it.

Windows 10 and 11: start `ferro-…-setup.exe`. It needs no administrator. The installer is not signed, so Windows warns about an unknown publisher: choose **More info**, then **Run anyway**. Ferro is then in the Start menu. Only the terminal app is in `ferro-console-…-x86_64-windows.zip`.

## Build it yourself

```bash
git clone https://github.com/SecCodeSmith/ferro-manager.git
cd ferro-manager
```

Both apps need OpenSSL and, on Linux, SQLite and libssh2 (`libssl-dev`, `libsqlite3-dev` and `libssh2-1-dev` on Debian and Ubuntu). The desktop app also needs GTK 4.12 or newer (`libgtk-4-dev`).

```bash
cargo run --release -p ferro-desktop
```

```bash
cargo run --release -p ferro-console
```

Release builds are made to be small: about 3 MB for each app.

## Start with folders or a server

On Linux `fe` starts the terminal app and `fe-ui` the desktop app. The long names are `ferro-console` and `ferro`.

Both apps take the same arguments. `--help` shows all of them:

```bash
ferro ~/Documents /tmp
```

```bash
ferro-console --connect anna@example.org
```

`--connect` also takes the name of a saved connection. Ferro never takes a password here.

## Keys

Both apps start with the same keys:

| Key | Action |
| --- | --- |
| Tab | Switch the panel. With text in the command line it completes programs, files and folders |
| Enter, Backspace | Open, go up |
| Space or Insert | Select the item and go on |
| +, -, * | Select or unselect by a pattern like `*.jpg`, invert |
| Ctrl+S | Jump to a name: type a part of it |
| F2 or Shift+F6 | Rename one or several items |
| F3, F4 | View or edit the file |
| F5, F6 | Copy or move to the other panel |
| F7 | New folder |
| F8 or Delete | Move to trash |
| Shift+Delete | Delete permanently, after a question |
| F9 | Menus: one letter for the menu, one for the entry. F9 L H opens an SSH address in the left panel |
| Any letter | Write a command: `cd` moves the panel, others run in its folder |
| Ctrl+O | Output of the commands |
| F1, F10 | All keys, exit |
| Ctrl+R | Read both folders again |
| Alt+F7 or Ctrl+F | Find files by name or by a text inside |
| Ctrl+Z, Ctrl+J | Undo, history |
| Ctrl+L, Ctrl+H | Type a path, show hidden files |
| Ctrl+B | Favourite folders, also on servers: open, add or remove them |

In the console app Alt+Enter puts the selected names into the command, and Alt+P and Alt+N bring back earlier commands. Commands have the whole terminal, so `vim` and `top` work. F3 uses the program in `PAGER`, and F4 the one in `VISUAL` or `EDITOR`. In the desktop app F4 opens the text editor of your desktop.

F2 with several selected items asks for a pattern: `Holiday ##` makes `Holiday 01.jpg`, `Holiday 02.jpg` and so on, and `*` is the old name. You see all new names first, and one Ctrl+Z brings the old ones back.

F9, L, L shows only the files that fit a pattern. F9, P, R compares the folders of both panels, and selects what is missing or differs.

F9, A, Z counts the size of the selected folders, or of all folders if the cursor is on the first row. This and finding files also work on servers, and neither follows links.

### Permissions and links

F9, A, S changes permissions, owner and group of the selected items on Linux and on servers, also of everything inside a folder. Only what you set is changed. F9, A, L makes a link to an item in the folder of the other panel. Links are never followed when permissions change. Ctrl+Z cannot undo permissions.

### Archives

Enter opens `.zip`, `.tar` (also with gz, bz2, xz and zst), `.7z` and `.rar` files like folders, for reading: copy files out with F5. Programs of your system unpack them. On Linux install `unzip` or `bsdtar` for zip, `7zip` for 7z and `unrar` for rar. Windows needs nothing more, but older versions cannot open every type. Archives with a password do not open.

### Your own keys

Press F9, S, Y to change keys: choose a command, press Enter, then press the new key. F9 itself never changes, so the menus always work. Both apps share the keys. They are in `~/.config/ferro/settings.toml`, where a command can also have several:

```toml
[keys]
copy = ["F5", "Ctrl+D"]
swap = []
```

### Colours

Ferro is dark if your system is dark, and changes together with it. F9, S, R sets light or dark for good. The terminal app looks at the system when it starts and when you come back to its window, but not over SSH.

### On Windows

The trash is the Recycle Bin, and the settings are in `%APPDATA%\Ferro`. A copy gets the permissions of its new folder. Hidden extra data of a file (alternate data streams) is lost without a message when the file is copied or moved to another drive, except the mark that it was downloaded.

## Servers

Press F9, L, H and type an address like `anna@example.org` to open a server in the left panel (F9, R, H for the right one). Saved servers are in the same menus and have a number. Ferro uses SFTP, your keys in `~/.ssh` and the same `known_hosts` file as OpenSSH. Passwords and passphrases are never saved.

Copy, move, delete, rename, new folder, view and edit work on a server as well. Deleting there is permanent, because a server has no trash. For F4 your editor gets a copy, and every time you save, Ferro saves the file on the server. If somebody else changed it meanwhile, Ferro asks first. Changes that could not be saved stay in `~/.local/state/ferro/edit`. If you close the window while a file may still be open in your editor, Ferro asks whether to save. Nothing on a server can be undone with Ctrl+Z.

### Other programs

Ferro lends its connection to other programs, so they need no login of their own. It works as long as Ferro is open, and only for you on this computer.

This is off at first. Press F9, S, S and switch it on.

| | Press | What happens |
| --- | --- | --- |
| VS Code | F9, C, V | The folder opens in VS Code, and every save goes to the server. The first time Ferro asks to add its extension |
| Drive | F9, C, M | The folder becomes a drive that every program can use. Ferro shows you where it is. F9, C, U removes it |
| Pictures, videos, music | F3 or Enter | They play from the server without a copy, and you can jump in a video. Pictures in the desktop app also work with sharing off |

Terminals, the search over all files and most language tools of VS Code need a folder of this computer. Map the folder as a drive and open the drive in VS Code for these. With `ferro --share` VS Code can use every server that you open in Ferro.

Drives need gvfs or kio-fuse on Linux, which GNOME and KDE Plasma normally have. Windows opens files on such a drive only up to 50 MB.

To log in with a key, open the server once with your password. Then press F9, C, K, create a key and choose **Allow on server**.

## Development

You need Rust with edition 2024 support, and Node.js 22.20 or newer for OpenSpec. OpenSpec is a development tool only and is never part of Ferro.

```bash
sudo apt install openssh-server openssh-client   # the tests start their own server
npm ci
npm run spec                       # check the specifications
cargo test
scripts/test-filesystems.sh ext4 btrfs xfs   # real file systems, needs sudo
FERRO_KILL_RUNS=1000 cargo test -p ferro-core --test kill   # before a release
```

The code has six parts. Each knows only the ones above it:

| Crate | What it does |
| --- | --- |
| `ferro-core` | Safe jobs on this computer, their journal, undo and recovery |
| `ferro-remote` | SSH, keys, and copying. A new kind of place implements the traits in `storage.rs` |
| `ferro-bridge` | Files of servers for other programs, and the extension for VS Code |
| `ferro-common` | What both apps share: words, menus, settings. Every job is a `RunningJob` |
| `ferro-desktop`, `ferro-console` | The two apps |

New functions start as a proposal in [`openspec/changes`](openspec/changes).

## Release notes

They are in [RELEASE-NOTES.md](RELEASE-NOTES.md) and in Ferro under F9, S, A.

## Licence

[MIT](LICENSE)
