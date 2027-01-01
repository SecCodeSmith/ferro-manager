# Add sharing

Status: **first version made**. The owner asked for drives, for VS Code through the connection of Ferro, and for pictures and videos from servers.

## Why

Files on a server could be used only inside Ferro, or one by one with F4. Every other program needed its own connection and its own login.

## What Changes

- A folder of a server can become a drive that every program sees.
- VS Code opens folders of a server through Ferro, with an extension that Ferro brings along.
- F3 and Enter show pictures, videos and sounds of a server without copying them first.

## Capabilities

### New Capabilities

- `server-sharing`: how other programs on this computer reach the files, and who may not.
- `server-drives`: a folder of a server as a drive.
- `server-media`: pictures, videos and sounds.

### Modified Capabilities

None.

## Out of scope

- A terminal on the server inside VS Code. Ferro has files only.
- A drive that stays after Ferro is closed.

## Impact

- New crate `ferro-bridge`, used by both apps. Only `httpdate` and `getrandom` are new, and both are small.
- Drives need gvfs or kio-fuse on Linux, and the service WebClient on Windows. Desktops have them already.
