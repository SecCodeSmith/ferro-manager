# Design

## Decisions

### 1. Editing uses a copy in a private folder

Each opened file gets its own folder in `~/.local/state/ferro/edit`, which only its owner can open. The name of the file stays, so the editor knows its type. The folder is removed when everything is on the server. With changes that the server lacks it always stays, and Ferro says where it is. It is not in `/tmp`, because a restart must not remove such changes.

### 2. A save never replaces a newer version

Ferro remembers size and time of the file when it was read, and compares them before every save and again just before the swap. If they differ, the person decides: another name, replace, or not now.

### 3. Saving swaps complete files

The content goes into a new `.part` file with the owner and the permissions of the old one, and then takes its place, like a transfer. If the new file cannot have the same owner, or the folder is protected, Ferro writes into the file itself. This is not as safe, but the complete version is on this computer, and the next save repeats it.

### 4. The console app waits, the desktop app looks

A program in the terminal ends, so the console app saves after that. A desktop does not tell when an editor is closed. So Ferro looks at the copy every second and saves each new version when it did not change between two looks.

### 5. A lost connection does not lose the changes

They wait until the person connects to the same server again, and are then saved with the same check.

## Risks

- **Editor is still open when Ferro is closed:** the copy is gone if it had no changes, so the editor cannot save there any more.
- **Crash while a file is open:** its copy stays in the folder and is not removed automatically, because it may have changes.
- **Same size in the same second:** SFTP version 3 has times in whole seconds, so such a change of somebody else is not noticed.
- **Files over 100 MB** are not opened. They can be copied.
