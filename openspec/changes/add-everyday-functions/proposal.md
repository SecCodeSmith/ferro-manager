# Add everyday functions

Status: **first version made**. The owner asked to build these functions before anything else.

## Why

Creating a folder, renaming, and looking into a file are needed every day. Without them a person has to leave Ferro or write commands.

## What Changes

- **Rename** (F2 or Shift+F6) and **New folder** (F7), as jobs with undo, history and recovery after a crash.
- **View** (F3) and **Edit** (F4) for files on this computer.
- All four are in the menu Actions, can have other keys, and stand in the row at the bottom.

## Capabilities

### New Capabilities

- `item-names`: renaming and creating folders.
- `view-and-edit`: looking into files and opening them in an editor.

### Modified Capabilities

- The row at the bottom of the desktop app has the keys F1 to F10 in order. Permanent delete and undo are no longer there, but keep their keys and menu entries.

## Out of scope

- The same on servers. That is the change `add-server-functions`, because nothing there can be undone.
- Renaming several items at once, and an editor inside Ferro.

## Impact

No new dependency.
