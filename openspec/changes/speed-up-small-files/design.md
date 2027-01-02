# Design

## Decisions

### 1. The same steps in the same order, for a group

One file needs: intention in the journal, temporary file, flush, intention in the journal, rename, flush of the folder. A group does each step for all its files before the next step begins. So every promise that holds before a step of one file also holds for the group.

Flushing is still one call for each file. But the kernel begins to write while the next files are read, and the first flush stores most of the others too. Flushing the whole disk with one call was rejected: it also waits for the data of other programs.

### 2. Every difficulty leaves the group

A group never asks. A file whose name is in use, that changed, that does not fit on the disk or that fails in any other way is left out and copied alone afterwards. There is only one place with the questions, and it stays as it was.

### 3. Size of a group

At most 256 files, because all of them are open and 1,024 is a usual limit. At most 8 MB, because pause and cancel wait for the flush. Files above 1 MB and groups below 8 files are copied alone.

### 4. Folders

A group can have files from several folders. New folders are still created one by one, because recovery recognises its own folder by being empty. A folder gets its details after the group with its last file, so that the time of the folder is right.

### 5. The journal knows first that a rename did not happen

Recovery takes a missing temporary file with the intention of a rename for a finished rename. So before such a temporary file is removed, the journal stores that the rename was given up. This was missing for single files too.

## Measured

Console app, 4 cores, ext4 on a fast virtual disk, 2027-01-02, middle of 3 runs.

| Case | Before | After | Midnight Commander 4.8.30 |
| --- | --- | --- | --- |
| 5,000 files of 4 KB in one folder | 5.68 s | 0.55 s | 0.52 s |
| 4,800 files in 640 folders | 4.86 s | 1.04 s | 0.56 s |
| One file of 1 GB | 0.86 s | 0.86 s | 0.37 s |

Midnight Commander does not wait until the files are on the disk. On a hard disk or USB stick the times are different; that was not measured.
