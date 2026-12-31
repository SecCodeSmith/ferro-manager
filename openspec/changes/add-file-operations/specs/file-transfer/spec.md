# Spec Delta

## Purpose

Defines how Ferro copies and moves files and folders on local Linux file systems, so that no file is lost, half-written under its real name, or overwritten by accident.

## ADDED Requirements

### Requirement: A copy appears only when it is complete

A copied file SHALL appear under its final name only after all of its content and kept details have been written and flushed to storage. Until then, unfinished data MUST use a clearly temporary name in the target folder.

#### Scenario: Successful copy
- **WHEN** a file is copied to a folder that has no file of that name
- **THEN** the target has the same content as the source
- **AND** no temporary file remains

#### Scenario: Copy is cancelled
- **WHEN** a copy is cancelled halfway through a file
- **THEN** no file exists under the final name
- **AND** the temporary file is removed

#### Scenario: Disk becomes full
- **WHEN** the target disk runs out of space during a file
- **THEN** no file exists under the final name
- **AND** the source is unchanged

#### Scenario: Process is killed
- **WHEN** the process is killed during a file
- **THEN** no incomplete file exists under the final name

### Requirement: Nothing is overwritten without a decision

A copy or move SHALL NOT replace an existing item unless the caller chose overwrite for it. This MUST also hold when the item appears after the job was planned.

#### Scenario: Name is already taken
- **WHEN** a file is copied to a folder that already has that name and no decision was given
- **THEN** the job asks for a decision and the existing file is unchanged

#### Scenario: Skip
- **WHEN** the decision is skip
- **THEN** both files are unchanged and the item is reported as skipped

#### Scenario: Keep both
- **WHEN** the decision is keep both
- **THEN** the existing file is unchanged and the new file gets a free name such as `report (2).pdf`

#### Scenario: Another program creates the file first
- **WHEN** another program creates the target name just before the copied file is put in place
- **THEN** that program's file is unchanged and the job asks for a decision

### Requirement: Missing protection is not hidden

If a file system offers no way to place a file without the risk of replacing another one, the job SHALL ask before it continues.

#### Scenario: No safe rename
- **WHEN** a file is copied to a file system with neither exclusive rename nor hard links
- **THEN** the job asks once, and the complete file has its final name after the caller agreed

### Requirement: Overwritten items go to trash first

When overwrite is chosen, the replaced item SHALL be moved to trash before the new item takes its name. If it cannot be moved to trash, the job MUST ask before replacing it permanently.

#### Scenario: Overwrite a file
- **WHEN** the decision is overwrite
- **THEN** the new file has the target name and the old file is in trash

#### Scenario: Trash is not available
- **WHEN** the decision is overwrite and the old file cannot be moved to trash
- **THEN** the old file stays in place until the caller confirms permanent replacement

### Requirement: Folders merge

Copying or moving a folder onto an existing folder SHALL merge their contents, and conflicts MUST be decided for each file inside.

#### Scenario: Folder already exists
- **WHEN** folder `a` with `one.txt` is copied onto an existing folder `a` with `two.txt`
- **THEN** the target folder contains both files

#### Scenario: File and folder share a name
- **WHEN** a file is copied to a name used by a folder
- **THEN** the job asks for a decision and does not merge them

### Requirement: A move never loses the only copy

A move SHALL keep the source until the complete item exists under its final name in the target.

#### Scenario: Same file system
- **WHEN** a file is moved within one file system
- **THEN** it is renamed in one step without copying its content

#### Scenario: Different file systems
- **WHEN** a file is moved to another file system
- **THEN** the source is removed only after the copy is complete and its size is checked

#### Scenario: Checksum check is on
- **WHEN** the caller turned on checksum checking and the copy differs from the source
- **THEN** the copy is removed, the source stays, and the item is reported as failed

#### Scenario: Checksum check by default
- **WHEN** the caller made no choice about checksum checking
- **THEN** moves between file systems are checked and copies are not

#### Scenario: Move is cancelled between files
- **WHEN** a folder move between file systems is cancelled
- **THEN** every file exists complete in the source, the target, or both

### Requirement: File details are kept

A copy SHALL keep content, permissions, modification time, extended attributes, access control lists and empty regions of sparse files. Details that cannot be kept MUST be reported for that item.

#### Scenario: Details are supported
- **WHEN** a file is copied to a file system that supports these details
- **THEN** the copy has the same permissions, modification time and extended attributes

#### Scenario: Detail is not supported
- **WHEN** a file with extended attributes is copied to a file system without them
- **THEN** the content is copied and the lost attributes are reported

#### Scenario: Sparse file
- **WHEN** a sparse file is copied to a file system that supports sparse files
- **THEN** the copy does not use storage for the empty regions

#### Scenario: Owner cannot be kept
- **WHEN** a set-user-ID program is copied and its owner cannot be kept
- **THEN** the copy does not have the set-user-ID permission and this is reported

### Requirement: Links are copied as links

Symbolic links SHALL be copied and moved as links and MUST NOT be followed.

#### Scenario: Link to a file outside the folder
- **WHEN** a folder with a symbolic link to an outside file is copied
- **THEN** the copy contains a link with the same target text and the outside file is untouched

#### Scenario: Broken link
- **WHEN** a symbolic link to a missing file is copied
- **THEN** the link is copied without an error

#### Scenario: Folder is replaced by a link during the job
- **WHEN** another program replaces a source or target folder with a symbolic link during the job
- **THEN** nothing outside the planned folders is read, written or removed

### Requirement: Impossible targets are refused

A job SHALL refuse to copy or move an item onto itself or a folder into itself, before anything is changed.

#### Scenario: Folder into its own subfolder
- **WHEN** folder `a` is copied to `a/b`
- **THEN** the job is refused and nothing is created

#### Scenario: Same file through another path
- **WHEN** source and target are the same file reached by different paths
- **THEN** the job is refused and the file is unchanged

### Requirement: Any Linux file name works

File names SHALL be handled as bytes, so names that are not valid UTF-8 are processed without being changed.

#### Scenario: Name is not valid UTF-8
- **WHEN** a file whose name contains the byte `0xFF` is copied
- **THEN** the copy has exactly the same name bytes

### Requirement: Special files are not copied as content

Devices, sockets and named pipes SHALL NOT be read. They MUST be skipped and reported when copied.

#### Scenario: Folder contains a named pipe
- **WHEN** a folder with a named pipe is copied
- **THEN** the other files are copied, the pipe is reported as skipped, and the job does not hang

### Requirement: A file that changes while copied is reported

If the size or modification time of a source changes while it is copied, the copy SHALL NOT be put in place as a success.

#### Scenario: Another program writes to the source
- **WHEN** another program changes the source during the copy
- **THEN** the item is reported as changed, and the caller can try again or skip it
