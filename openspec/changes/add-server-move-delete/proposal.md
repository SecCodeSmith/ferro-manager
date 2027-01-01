# Add move and delete on servers

Status: **first version made**. The owner asked for both.

## Why

On a server Ferro could only copy. To tidy up there, a person needed another program.

## What Changes

- **Move** works to, from, between and on servers.
- **Delete** works on servers. F8 asks for a permanent delete there, because a server has no trash.
- Closing the window while an editor has a file of a server open asks whether to save.

## Capabilities

### New Capabilities

- `server-move`: moving items when a server is involved.
- `server-delete`: deleting on a server.

### Modified Capabilities

- `server-edit`: closing the window asks about open files.

## Out of scope

- Undo and a trash on servers.
- Running commands on a server. They could be a faster way to delete, but not every server allows them.

## Impact

No new dependency.
