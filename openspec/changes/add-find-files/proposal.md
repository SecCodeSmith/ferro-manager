# Add finding files and the size of folders

Status: **accepted**. The owner asked for it.

## Why

People look for files whose place they forgot, and for the folders that fill the disk. Today they need commands for both.

## What Changes

- The menu Actions has **Find files** (Alt+F7 or Ctrl+F). It looks for names, and for a text in files, from the folder of the active panel downwards.
- The results are a list. **Go to** opens the folder of an item with the cursor on it.
- The menu Actions has **Folder size**. It counts the selected folders, or all folders if the cursor is on the row for the folder above. The panel shows the sizes and can sort by them.
- Both work here and on servers, can be stopped, and never follow links.

## Capabilities

### New Capabilities

- `find-files`: looking for files by name and content.
- `folder-size`: counting what folders hold.

### Modified Capabilities

None.

## Out of scope

- Looking for dates, sizes or regular expressions.
- Text in files that are not plain text, such as PDF, office files, archives and UTF-16.
- Large and small letters beyond A to Z in the text of a file. In names all letters are the same.
- An index. Every search reads the folders.

## Impact

No new dependency.
