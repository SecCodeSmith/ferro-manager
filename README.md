# Ferro

A light two-panel file manager for Linux, written in Rust. It has a desktop app (GTK 4) and a console app for the terminal. Both use a library that is built and tested not to lose files, even if it is killed in the middle of a job.

![Ferro with two folders side by side](docs/ferro.png)

![Dark colours](docs/dark.png)

![Ferro in a terminal](docs/console.png)

![A server in the right panel](docs/server.png)

**Status:** first version, for testing with copies of your files. Creating folders and renaming are not there yet. On servers you can look around and copy, but not move or delete.

## Run

Both apps need OpenSSL (`libssl-dev` on Debian and Ubuntu). The desktop app also needs GTK 4.12 or newer (`libgtk-4-dev`).

```bash
cargo run --release -p ferro-desktop
```

```bash
cargo run --release -p ferro-console
```

Release builds are made to be small: about 2.9 MB for each app. The settings for that are in `Cargo.toml` and `.cargo/config.toml`.

Both apps start with the same keys:

| Key | Action |
| --- | --- |
| Tab | Switch the panel |
| Enter, Backspace | Open, go up |
| F5, F6 | Copy or move to the other panel |
| F8 or Delete | Move to trash |
| Shift+Delete | Delete permanently, after a question |
| F9 | Menus: one letter for the menu, one for the entry. F9 L H opens an SSH address in the left panel |
| Any letter | Write a command: `cd` moves the panel, others run in its folder |
| Ctrl+O | Output of the commands |
| F1, F10 | All keys, exit |
| Ctrl+R | Read both folders again |
| Ctrl+Z, Ctrl+J | Undo, history |
| Ctrl+L, Ctrl+H | Type a path, show hidden files |

In the console app Alt+Enter puts the selected names into the command, and Alt+P and Alt+N bring back earlier commands. Commands have the whole terminal, so `vim` and `top` work.

### Your own keys

Press F9, S, Y to change keys: choose a command, press Enter, then press the new key. F9 itself never changes, so the menus always work. Both apps share the keys. They are in `~/.config/ferro/settings.toml`, where a command can also have several:

```toml
[keys]
copy = ["F5", "Ctrl+D"]
swap = []
```

## Servers

Press F9, L, H and type an address like `anna@example.org` to open a server in the left panel (F9, R, H for the right one). Saved servers are in the same menus and have a number. Ferro uses SFTP, your keys in `~/.ssh` and the same `known_hosts` file as OpenSSH. Passwords and passphrases are never saved.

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

The changes in work are [`add-file-operations`](openspec/changes/add-file-operations/proposal.md), [`add-desktop-app`](openspec/changes/add-desktop-app/proposal.md), [`add-remote-connections`](openspec/changes/add-remote-connections/proposal.md), [`add-settings`](openspec/changes/add-settings/proposal.md), [`add-menu-row`](openspec/changes/add-menu-row/proposal.md), [`add-command-line`](openspec/changes/add-command-line/proposal.md) and [`add-console-app`](openspec/changes/add-console-app/proposal.md).

## GitHub Actions

| Workflow | When | What |
| --- | --- | --- |
| [CI](.github/workflows/ci.yml) | Pull requests, main, before a release | Format, lints, all tests, real file systems, specifications, licences and known security holes, the scripts and workflows |
| [Review](.github/workflows/review.yml) | Pull requests | Claude writes comments. It never blocks |
| [Removed tests](.github/workflows/removed-tests.yml) | Pull requests | Finds tests that were removed, switched off or lost checks. Claude finds out why. Without a good reason it fails |
| [Release](.github/workflows/release.yml) | By hand | Raises the version, checks, builds, tags and releases. Claude writes the release notes |

To set it up:

1. Add the secret `ANTHROPIC_API_KEY` (or `CLAUDE_CODE_OAUTH_TOKEN`) under Settings, Secrets and variables, Actions. Without it the review is left out, removed tests need a person, and a release lists its commits.
2. Create the label `tests removed on purpose`. With it a maintainer accepts removed tests without Claude.
3. Protect `main` and require the checks **All checks** and **Tests are kept**. The release pushes a commit to `main`, so GitHub Actions has to be allowed to pass the rule.

To release, open Actions, Release, Run workflow, and choose the step. Choose `none` the first time to release the version as it is. Nothing is pushed before every check and the build have passed.

GitHub gives no secrets to pull requests from forks, so Claude does not run there. If one removes tests, a maintainer has to look and set the label.

## Release notes

They are in [RELEASE-NOTES.md](RELEASE-NOTES.md) and in Ferro under F9, S, A. The release workflow adds the notes for a new version. If you write a section for it yourself before the release, yours is used.

## Licence

[MIT](LICENSE)
