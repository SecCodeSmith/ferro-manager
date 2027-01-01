# Add archives

Status: **accepted**. The owner asked for it.

## Why

People want to look into an archive and take single files out of it, without unpacking it somewhere and cleaning up later.

## What Changes

- Enter or a double click on an archive opens it like a folder, for reading.
- Copy, view and find work in it like in every folder.
- Everything that would change the archive gives a clear message.

## Capabilities

### New Capabilities

- `archives`: opening archives like folders, and cleaning up after them.

### Modified Capabilities

None.

## Out of scope

- Changing and creating archives.
- Archives with a password.
- Opening an archive on a server without a copy.
- Documents that are archives inside, such as `.docx`, `.odt` and `.jar`.

## Impact

No new dependency, also not for the packages. Programs of the system unpack: `tar`, and for the other types `bsdtar`, `unzip`, `7z` or `unrar` if they are installed. Windows has its own `tar.exe`.
