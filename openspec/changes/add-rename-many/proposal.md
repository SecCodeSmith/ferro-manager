# Rename several items

Status: **accepted**. The owner asked for it.

## Why

Pictures from a camera or a set of papers often need names of one kind. Renaming them one after the other is slow, and a loop in a shell can replace files.

## What Changes

- F2 with several selected items asks for a pattern such as `Holiday ##`, and for a text to replace in the old names.
- Ferro shows the list of old and new names before anything changes.
- On this computer it is one job, and one Ctrl+Z gives all old names back.
- On a server the items are renamed one after the other, without undo.

## Capabilities

### New Capabilities

- `rename-many`: new names for several items at once.

### Modified Capabilities

- `item-names`: F2 with several items no longer says that it needs one item.

## Out of scope

- Regular expressions, dates and details of photos in the names.
- Another first number than 1.
- Names that go around in a circle, such as swapping two names.
- Items in different folders.

## Impact

No new dependency. The journal keeps its form, so an older Ferro can read, undo and continue such a job.
