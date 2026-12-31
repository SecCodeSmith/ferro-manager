# Add remote connections

Status: **waiting for review**. The owner asked for a menu on F9 with connection settings, a window for opening connections, and support for SSH keys. This text and a first version were made together. The owner has not accepted the details yet.

## Why

Many people keep files on a server. They want to see a server in one panel and their computer in the other, and copy between them, without another program.

## What Changes

- F9 opens a menu at the top with **Open connection**, **Connection settings**, **SSH keys** and **Disconnect**.
- A panel can show a folder on a server over SFTP.
- F5 copies between this computer and a server, or between two servers.
- Host keys are checked with the same `known_hosts` file that OpenSSH uses.
- SSH keys can be created, imported, protected with a passphrase, copied, allowed on a server and moved to trash.

## Capabilities

### New Capabilities

- `server-connections`: saved connections, host keys and login.
- `server-transfer`: copying between this computer and a server.
- `ssh-keys`: the keys in `~/.ssh`.
- `connection-menu`: the menu and its windows.

### Modified Capabilities

None.

## Out of scope

- Moving, deleting, renaming and creating folders on a server. There is no trash and no undo there.
- Continuing a copy after a crash. Copies with a server are not in the job journal or the history.
- Saving passwords and passphrases. This needs the password vault.
- Opening a file on a server in another program.
- FTP, SMB, WebDAV, jump hosts, `~/.ssh/config`, hardware keys and host certificates.

## Impact

- New crate `crates/ferro-remote`. `ferro-core` only makes its function for numbered names public.
- New dependencies, listed in `design.md`. Building needs the package `libssl-dev`.
- Tests need `openssh-server`, `openssh-client` and start their own server on a local port.
