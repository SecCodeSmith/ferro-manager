# Ferro

A light two-panel file manager for Linux, written in Rust. It has a desktop app (GTK 4) and a console app for the terminal. Both use a library that is built and tested not to lose files, even if it is killed in the middle of a job.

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

The console app:

![Ferro in a terminal](docs/console.png)

## Install

Download a file from the [latest release](https://github.com/SecCodeSmith/ferro-manager/releases/latest). `ferro` has both apps, `ferro-console` only the one for the terminal.

Ubuntu 24.04, Debian 13 or newer:

```bash
sudo apt install ./ferro_*_amd64.deb
```

Fedora. The package is not signed, so Fedora has to be told to accept it:

```bash
sudo dnf install --nogpgcheck ./ferro-*.x86_64.rpm
```

Other systems: unpack the `.tar.gz` file and start `ferro` or `ferro-console` in it.

## Build it yourself

```bash
git clone https://github.com/SecCodeSmith/ferro-manager.git
cd ferro-manager
```

Both apps need OpenSSL (`libssl-dev` on Debian and Ubuntu). The desktop app also needs GTK 4.12 or newer (`libgtk-4-dev`).

```bash
cargo run --release -p ferro-desktop
```

```bash
cargo run --release -p ferro-console
```

Release builds are made to be small: about 3 MB for each app. The settings for that are in `Cargo.toml` and `.cargo/config.toml`.

Both apps start with the same keys:

| Key | Action |
| --- | --- |
| Tab | Switch the panel |
| Enter, Backspace | Open, go up |
| F2 or Shift+F6 | Rename |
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
| Ctrl+Z, Ctrl+J | Undo, history |
| Ctrl+L, Ctrl+H | Type a path, show hidden files |

In the console app Alt+Enter puts the selected names into the command, and Alt+P and Alt+N bring back earlier commands. Commands have the whole terminal, so `vim` and `top` work. F3 uses the program in `PAGER`, and F4 the one in `VISUAL` or `EDITOR`. In the desktop app F4 opens the text editor of your desktop.

### Your own keys

Press F9, S, Y to change keys: choose a command, press Enter, then press the new key. F9 itself never changes, so the menus always work. Both apps share the keys. They are in `~/.config/ferro/settings.toml`, where a command can also have several:

```toml
[keys]
copy = ["F5", "Ctrl+D"]
swap = []
```

## Servers

Press F9, L, H and type an address like `anna@example.org` to open a server in the left panel (F9, R, H for the right one). Saved servers are in the same menus and have a number. Ferro uses SFTP, your keys in `~/.ssh` and the same `known_hosts` file as OpenSSH. Passwords and passphrases are never saved.

Copy, move, delete, rename, new folder, view and edit work on a server as well. Deleting there is permanent, because a server has no trash. For F4 your editor gets a copy, and every time you save, Ferro saves the file on the server. If somebody else changed it meanwhile, Ferro asks first. Changes that could not be saved stay in `~/.local/state/ferro/edit`. If you close the window while a file may still be open in your editor, Ferro asks whether to save. Nothing on a server can be undone with Ctrl+Z.

To log in with a key, open the server once with your password. Then press F9, C, K, create a key and choose **Allow on server**.

## Development

You need Rust with edition 2024 support, and Node.js 22.20 or newer for OpenSpec. OpenSpec is a development tool only and is never part of Ferro.

```bash
sudo apt install openssh-server openssh-client   # the tests start their own server
npm ci
npx openspec init --tools claude   # optional: installs the OpenSpec skills for Claude Code
npm run spec                       # check the specifications
cargo test
scripts/test-filesystems.sh ext4 btrfs xfs   # real file systems, needs sudo
FERRO_KILL_RUNS=1000 cargo test -p ferro-core --test kill   # before a release
```

The code has five parts. Each knows only the ones above it:

| Crate | What it does |
| --- | --- |
| `ferro-core` | Safe jobs on this computer, their journal, undo and recovery |
| `ferro-remote` | SSH, keys, and copying. A new kind of place implements the traits in `storage.rs` |
| `ferro-common` | What both apps share: words, menus, settings. Every job is a `RunningJob` |
| `ferro-desktop`, `ferro-console` | The two apps |

Work goes through OpenSpec: propose, approve, build, archive. No feature code is written before its change is accepted.

The changes in work are [`add-file-operations`](openspec/changes/add-file-operations/proposal.md), [`add-desktop-app`](openspec/changes/add-desktop-app/proposal.md), [`add-remote-connections`](openspec/changes/add-remote-connections/proposal.md), [`add-settings`](openspec/changes/add-settings/proposal.md), [`add-menu-row`](openspec/changes/add-menu-row/proposal.md), [`add-command-line`](openspec/changes/add-command-line/proposal.md), [`add-console-app`](openspec/changes/add-console-app/proposal.md), [`add-everyday-functions`](openspec/changes/add-everyday-functions/proposal.md), [`add-server-functions`](openspec/changes/add-server-functions/proposal.md), [`add-server-move-delete`](openspec/changes/add-server-move-delete/proposal.md) and [`add-packages`](openspec/changes/add-packages/proposal.md).

## GitHub Actions

| Workflow | When | What |
| --- | --- | --- |
| [CI](.github/workflows/ci.yml) | Pull requests, main, before a release | Format, lints, all tests, real file systems, specifications, licences and known security holes, the scripts and workflows, and the packages on Ubuntu, Debian and Fedora |
| [Review](.github/workflows/review.yml) | Pull requests | Claude writes comments. It never blocks |
| [Removed tests](.github/workflows/removed-tests.yml) | Pull requests | Finds tests that were removed, switched off or lost checks. Claude finds out why. Without a good reason it fails |
| [Release](.github/workflows/release.yml) | By hand | Raises the version, checks, builds, tags and releases. Claude writes the release notes |

To set it up:

1. Connect Claude, as described below. This is done for this repository. Without it the review is left out, removed tests need a person, and a release lists its commits.
2. Create the label `tests removed on purpose`. With it a maintainer accepts removed tests without Claude.
3. Protect `main` and require the checks **All checks** and **Tests are kept**. The release pushes a commit to `main`, so GitHub Actions has to be allowed to pass the rule.

### Connect Claude

No key is stored. GitHub signs who a run is (`https://token.actions.githubusercontent.com`), and Anthropic gives it access for a few minutes. The rule for this is in the Claude Console under [Workload identity](https://platform.claude.com/keys/workload-identity). It has to accept this subject for pushes, pull requests and runs by hand:

```text
repo:SecCodeSmith@65301188/ferro-manager@1520075956:*
```

Its IDs are in the three workflows that use Claude. They are names, not secrets. A fork needs its own rule, and its own name in `HAS_CLAUDE`. If a run is refused, the reason is in the [history](https://platform.claude.com/keys/workload-identity?tab=history).

To release, open Actions, Release, Run workflow, and choose the step. Choose `none` the first time to release the version as it is. Nothing is pushed before every check and the build have passed.

GitHub gives no identity to pull requests from forks, so Claude does not run there. If one removes tests, a maintainer has to look and set the label.

## Release notes

They are in [RELEASE-NOTES.md](RELEASE-NOTES.md) and in Ferro under F9, S, A. The release workflow adds the notes for a new version. If you write a section for it yourself before the release, yours is used.

## Licence

[MIT](LICENSE)
