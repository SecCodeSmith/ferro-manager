# Spec Delta

## Purpose

Defines how files are copied between this computer and a server without losing data.

## ADDED Requirements

### Requirement: Copy in both directions

Ferro SHALL copy files and folders to and from a server with content, permissions and time. The final name MUST appear only when the file is complete.

#### Scenario: There and back
- **WHEN** a folder is uploaded and downloaded again
- **THEN** content, permissions, times and names that are not valid UTF-8 are the same

#### Scenario: Links and special files
- **WHEN** a folder contains a symbolic link or a named pipe
- **THEN** it is reported as failed, and everything else is copied

### Requirement: Existing items are never lost silently

If a name is in use, Ferro SHALL ask. It offers skip, keep both and, for files, replace. Folders are merged.

#### Scenario: Name is in use on the server
- **WHEN** the target has a file with this name
- **THEN** skip leaves it, keep both uses a free name, and replace leaves only the new file

#### Scenario: Name appears during the copy
- **WHEN** another program creates the name while the content is copied
- **THEN** its file is unchanged and Ferro asks

### Requirement: Unfinished files are cleaned up

Ferro SHALL remove an unfinished file after a cancel or an error, if it can still reach it.

#### Scenario: Cancel a transfer
- **WHEN** a transfer is cancelled
- **THEN** its unfinished file is removed and finished files stay

#### Scenario: Connection is lost
- **WHEN** the server disappears during a copy
- **THEN** the transfer ends, every open item is reported, and no incomplete file has a final name

#### Scenario: Target disk is full
- **WHEN** the disk of the target has no space left
- **THEN** the item is reported as failed and its unfinished file is removed

#### Scenario: No permission on the server
- **WHEN** a folder on the server cannot be written
- **THEN** the item is reported with this reason

#### Scenario: Ferro is killed during a transfer
- **WHEN** the process is killed at any moment
- **THEN** every file with a final name is complete
