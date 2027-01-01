# Add packages

Status: **first version made**. The owner asked for `.deb`, `.rpm` and one version with both apps.

## Why

A release had only archives, one for each app. People had to put the files in place themselves, and Ferro was not in the menu of the desktop.

## What Changes

- `ferro` holds both apps, as `.deb`, `.rpm` and `.tar.xz`.
- `ferro-ui` holds only the app for the desktop. Its download is below 1 MB too.
- `ferro-console` holds only the app for the terminal, for computers without a desktop.
- The packages bring a menu entry and an icon.

## Capabilities

### New Capabilities

- `packages`: what a release contains.

## Out of scope

- Signed packages and a repository with updates. Both need a key that somebody has to keep.
- Other processors than x86-64.

## Impact

No new dependency in the apps. On Linux they use the SQLite and the libssh2 of the system, like OpenSSL before. Building a release needs `rpm`.
