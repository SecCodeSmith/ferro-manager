# Add permissions and links

Status: **accepted**. The owner asked for it.

## Why

People who look after a server change permissions and owners and make links all the time. Until now they had to leave Ferro and write commands for it.

## What Changes

- The menu Actions has the entry **Permissions**. It shows and changes who may read, write and run the selected items, and their owner and group. It works on Linux and on servers.
- The menu Actions has the entry **Create link**. It makes a link to the selected item in the folder of the other panel, here or on a server.

## Capabilities

### New Capabilities

- `permissions`: who may use files and folders, and who owns them.
- `links`: links to files and folders.

### Modified Capabilities

None.

## Out of scope

- Permissions of Windows, and lists of permissions for single users (ACL).
- Undo with Ctrl+Z.
- Changing where a link leads.

## Impact

No new dependency. `ferro-remote` gets small steps for the permissions, the owner and links of a server.
