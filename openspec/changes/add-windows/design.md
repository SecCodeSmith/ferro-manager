# Design

## Decisions

### 1. Each system has its own steps, the jobs are shared

The jobs, the journal, recovery and undo stay one code. Only the single steps on files differ. They have the same names and promises on both systems, in `sys/unix.rs` and `sys/windows.rs`. Code above them has no `cfg`, except where a whole function exists on one system only.

### 2. Never replace by accident

`MoveFileEx` without `MOVEFILE_REPLACE_EXISTING` renames and never replaces, for files and folders. `MOVEFILE_WRITE_THROUGH` waits until it is stored. `std::fs::rename` replaces, so it is used only where replacing is intended.

### 3. Links and junctions are never followed by a job

Symbolic links, junctions and other reparse points that redirect count as links. Folders on the way are checked and held open without sharing deletion, so nobody can swap them during a step. Cloud placeholders (OneDrive) are files, not links.

### 4. The Recycle Bin is the trash

An item goes to `$Recycle.Bin\<SID>` of its own drive as `$R…` with its `$I…` information file, in the format of Windows 10. The `$I` file is written first, as with `.trashinfo` on Linux, so that recovery and undo work the same way. Drives without a Recycle Bin have no trash, and Ferro asks whether to delete permanently.

### 5. Own data

State is in `%LOCALAPPDATA%\Ferro`, settings in `%APPDATA%\Ferro`. Both are readable only for the person, because Windows gives the profile folder these permissions. SSH keys and `known_hosts` stay in `%USERPROFILE%\.ssh`, shared with OpenSSH for Windows.

### 6. Names from servers

A server can have names that Windows cannot store or reads in another way: `a:b`, `CON`, `x\..\y`, `end.`. Such an item is reported and skipped. It is never renamed silently and never written to another place.

### 7. Commands

Commands run in the program in `COMSPEC`, normally `cmd.exe`. A command is stopped together with what it started.

## Risks

- **Flushing folders:** Windows cannot flush a folder. NTFS keeps its own journal, and renames wait until they are stored. FAT drives are less safe than on Linux.
- **Case:** `a.txt` and `A.TXT` are the same file. Renaming only the case has to work and must not look like a conflict.
