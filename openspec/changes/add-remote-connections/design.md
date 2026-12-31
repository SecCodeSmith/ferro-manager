# Design

## Context

`ferro-core` works with local files only and has no async runtime. A connection is slow and can break at any moment, so it needs its own library.

## Goals

- Nothing secret is sent before the server has proved who it is.
- No passphrase or password is written to disk.
- A broken connection never damages a file that was there before.

## Decisions

### 1. Host keys come first

The library has two steps. The first one reaches the server and compares its host key. Only the second one logs in, and it refuses to run while the key is not trusted. A new key is shown and must be accepted. A changed or revoked key cannot be accepted inside Ferro at all, because this is what an attack looks like.

The known key types are requested first. Otherwise a server with several keys could answer with another type, and this would look like an attack.

### 2. Secrets

| Secret | On disk | In RAM |
| --- | --- | --- |
| Password | Never | Until the login ends. Ferro's own copy is overwritten, but GTK and libssh2 can leave copies |
| Passphrase | Never | The same |
| Private key | In `~/.ssh` with mode 0600, encrypted with AES-256 and bcrypt if it has a passphrase | While it is created, changed or used |

The settings file has names, addresses and paths of keys, and mode 0600.

### 3. Safe names on both sides

The content goes into a new file, `.ferro-<random>.part`, in the target folder. Its size is compared, and then it is renamed. The rename never replaces another item. To replace a file, the old one is put aside first, so there is always a complete file.

### 4. No journal

The journal of `ferro-core` depends on inode numbers and local locks, which SFTP does not have. After a crash, files with a final name are complete, and one `.part` file can remain. It is not removed automatically.

### 5. Deleting a key uses the trash

So it can be undone. Ferro says that the key stays readable in the trash.

## Crates

| Crate | Purpose |
| --- | --- |
| `ssh2` | SSH and SFTP. It contains libssh2 (BSD licence) and uses the system's OpenSSL. It works without an async runtime |
| `ssh-key` | Reads, creates and encrypts OpenSSH keys, reads `known_hosts` |
| `hmac`, `sha1` | Compare hashed names in `known_hosts`. The format demands SHA-1 |
| `getrandom` | Random numbers for keys and names |
| `zeroize` | Overwrites secrets in RAM |
| `serde`, `toml` | The settings file |

## Risks

- **Race on a server:** SFTP version 3 has no promise that a rename never replaces a file. OpenSSH keeps this promise for files. For other servers Ferro checks the name just before, and a very small gap remains.
- **Same size, other content:** SSH protects the data on its way, but Ferro does not read the file on the server again.
- **File systems without a safe rename**, such as exFAT on some kernels, cannot be the target of a download. The item is reported as failed.
- **Two people replace the same file:** the last one wins.

## Open Questions

1. Should Ferro delete, rename and create folders on servers? Recommendation: **yes, as its own change**, with a clear question, because nothing there can be undone.
2. Should Ferro read hosts from `~/.ssh/config`? Recommendation: **yes, later**, for name, user, port and key.
3. Should passwords be saved? Recommendation: **only in the vault or the desktop's keyring**. Keys are the better way.
