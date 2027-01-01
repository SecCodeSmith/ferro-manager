# Add server functions

Status: **first version made**. The owner asked for rename, new folder, view and edit on servers.

## Why

These four functions worked only on this computer. To change one line in a file on a server, a person had to copy it here, edit it and copy it back.

## What Changes

- **Rename** and **New folder** work on a server, with the same keys and forms.
- **View** and **Edit** open a file of a server. What the editor saves goes back to the server.

## Capabilities

### New Capabilities

- `server-item-names`: renaming and creating folders on a server.
- `server-edit`: looking into files of a server and editing them.

## Out of scope

- Undo on servers. The journal needs inode numbers and locks that SFTP does not have.
- Moving and deleting, which is the change `add-server-move-delete`, and running commands on a server.

## Impact

No new dependency. Edited files are kept in `~/.local/state/ferro/edit` while they are open.
