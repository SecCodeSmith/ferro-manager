# Design

## Decisions

### 1. Each system has its own steps, the jobs are shared

The jobs, the journal, recovery and undo stay one code. Only the single steps on files differ. They have the same names and promises on both systems, in `sys/unix.rs` and `sys/windows.rs`. Code above them has no `cfg`, except where a whole function exists on one system only.

### 2. Never replace by accident

`MoveFileEx` without `MOVEFILE_REPLACE_EXISTING` renames and never replaces, for files and folders. `MOVEFILE_WRITE_THROUGH` waits until it is stored. `std::fs::rename` replaces, so it is used only where replacing is intended. After it, the file is flushed, which stores its new name too.

Some disks accept another case of a name but keep the old one. So after such a rename the folder is listed, and recovery looks at the listed name as well.

### 3. Links and junctions are never followed by a job

Symbolic links, junctions and other reparse points that redirect count as links. Folders on the way are checked and held open without sharing deletion, so nobody can swap them during a step. Cloud placeholders (OneDrive) are files, not links. Windows marks the reparse points that redirect. A folder with an unmarked one counts as a link if its real path is elsewhere.

A junction is copied as a junction. The small crate `junction` (MIT) creates it, because the standard library cannot and our own code has no `unsafe`. A disk that is mounted in a folder can be entered, but it is not copied or removed as an item.

### 4. The Recycle Bin is the trash

An item goes to `$Recycle.Bin\<SID>` of its own drive as `$R…` with its `$I…` information file, in the format of Windows 10. The `$I` file is written first, as with `.trashinfo` on Linux, so that recovery and undo work the same way. Drives without a Recycle Bin have no trash, and Ferro asks whether to delete permanently.

Ferro creates the folder of the person in `$Recycle.Bin` if it is missing, but never `$Recycle.Bin` itself. With wrong permissions other people could read removed files, and Explorer would call the bin damaged. Only fixed drives are used, as in Explorer.

`home_trash` in the configuration is empty on Windows. A folder that is set there is used like a bin for its own drive. The tests need that.

### 5. Own data

State is in `%LOCALAPPDATA%\Ferro`, settings in `%APPDATA%\Ferro`. Both are readable only for the person, because Windows gives the profile folder these permissions. SSH keys and `known_hosts` stay in `%USERPROFILE%\.ssh`, shared with OpenSSH for Windows.

### 6. Names from servers

A server can have names that Windows cannot store or reads in another way: `a:b`, `CON`, `x\..\y`, `end.`. Such an item is reported and skipped. It is never renamed silently and never written to another place.

### 7. Commands

Commands run in the program in `COMSPEC`, normally `cmd.exe`. A command is stopped together with what it started.

## Risks

- **Flushing folders:** Windows cannot flush a folder. NTFS keeps its own journal, and renames wait until they are stored. FAT drives are less safe than on Linux.
- **Case:** `a.txt` and `A.TXT` are the same file. Renaming only the case has to work and must not look like a conflict.
- **Hidden parts of files:** NTFS files can have alternate data streams. There is no safe way to list them, so a copy keeps only the mark of a download (`Zone.Identifier`). Other streams are lost in a copy, and in a move to another disk, without a note. A move on the same disk keeps everything.
- **Permissions:** A copy gets the permissions of its new folder, as in Explorer. Own permissions of a file are not copied and not reported.
- **Sparse and compressed files:** The copy is a normal file.
- **Comparing after a copy:** Windows has no safe way to forget cached content, so the comparison can read from memory and not from the disk.
- **Names that are not valid Unicode:** Such files are moved with a hard link. Such folders cannot be moved or renamed, and Ferro says so.
- **Missing drives:** If the drive of an interrupted job is not connected, the job waits. Otherwise all its items would look removed.
