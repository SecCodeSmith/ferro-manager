# Design

## Decisions

### 1. On one machine a move is a rename

It takes one request, however large the folder is. If the target has a folder with this name, or the server cannot rename (another disk, for example), Ferro goes through the content. Files are then renamed one by one, or copied and removed.

### 2. An original is put aside before it is removed

Both paths can lead to the same file: a link, or a connection to this computer. Comparing paths does not find this, and SFTP has no inode numbers. So Ferro gives the original a temporary name after the copy and looks for the copy once more. If it is gone, both were the same file, and the original gets its name back. The same look finds an original that changed during the copy. It stays.

### 3. The new name is on the disk first

When moving to this computer, the file and its folder are flushed before the original is removed.

### 4. Delete removes only what was counted

Everything is listed before the question, and only these items are removed. A folder with something new in it stays. Links are removed and never followed.

### 5. Closing asks while a file is open

A desktop does not tell when an editor is closed, and Ferro cannot see text that was not saved there. So it asks whenever a file of a server was opened for editing. "Save and close" waits until every saved version is on its server. If one has a problem, Ferro stays open.

## Risks

- **No undo** for anything on a server.
- **Power failure of the server:** SFTP cannot flush folders, so a file that was just moved there can be lost if the server fails at this moment.
- **Crash during a move:** every file is complete in at least one place. One original can keep a temporary name, `.ferro-<random>.old`, and a finished file can be in both places.
- **Somebody else changes folders during a delete:** SFTP works with paths. A person with write access to the same folder could put a link in the place of a folder while Ferro deletes inside it. Do not delete in folders that hostile users can write.
