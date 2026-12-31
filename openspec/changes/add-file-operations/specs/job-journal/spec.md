# Spec Delta

## Purpose

Defines the record that Ferro keeps of every file job, so that jobs can be undone and an interrupted job is recovered without losing files.

## ADDED Requirements

### Requirement: Each change is recorded before it happens

The journal SHALL store the intended step on disk before the step changes a file, and its result afterwards. If the journal cannot be written, the job MUST stop before the change.

#### Scenario: Journal cannot be written
- **WHEN** the journal's disk is full
- **THEN** the job stops with a clear error and the next step is not started

### Requirement: Interrupted jobs are recovered

After a crash or kill, the next start SHALL find the unfinished job and determine the real state of each item from the file system. Recovery MUST NOT lose a file.

#### Scenario: Killed at any point
- **WHEN** the process is killed at any point of a copy, move, overwrite or delete, and recovery runs
- **THEN** each original file exists complete at its source, its target or in trash

#### Scenario: Leftover temporary file
- **WHEN** recovery finds a temporary file recorded by an interrupted job
- **THEN** that file is removed and no other file is

#### Scenario: Continue the job
- **WHEN** the caller continues an interrupted job
- **THEN** finished items are not processed again and the remaining items are completed

#### Scenario: Recovery is interrupted
- **WHEN** the process is killed during recovery and recovery runs again
- **THEN** the result is the same as after one complete recovery

### Requirement: Finished jobs can be undone

Undo SHALL reverse the finished steps of a copy, move, overwrite or normal delete in reverse order. Permanent delete MUST be marked as impossible to undo before it starts.

#### Scenario: Undo a copy
- **WHEN** a copy is undone
- **THEN** the copied files are in trash and the sources are unchanged

#### Scenario: Undo a move
- **WHEN** a move is undone
- **THEN** the files are back at their original paths

#### Scenario: Undo an overwrite
- **WHEN** an overwrite is undone
- **THEN** the old file is back at its path and the new copy is in trash

#### Scenario: Undo a delete
- **WHEN** a normal delete is undone
- **THEN** the files are back at their original paths

### Requirement: Undo never destroys newer work

Undo SHALL skip and report every item that changed after the job, and MUST NOT overwrite an item that now uses an original path.

#### Scenario: Copied file was edited
- **WHEN** a copied file was edited after the job and the copy is undone
- **THEN** the edited file stays and is reported

#### Scenario: Folder has new files
- **WHEN** a folder created by the job now contains a new file and the copy is undone
- **THEN** the folder and the new file stay

### Requirement: Two programs do not damage the journal

Several Ferro processes of one user SHALL be able to use the journal at the same time, and MUST NOT recover a job that is still running in another process.

#### Scenario: Second window opens during a job
- **WHEN** a second process starts while the first is running a job
- **THEN** the running job is not treated as interrupted

### Requirement: The journal stays private and small

The journal SHALL be readable only by its owner, MUST contain paths and file details but no file content, and MUST remove finished jobs older than 30 days.

#### Scenario: Journal is created
- **WHEN** the journal is created
- **THEN** only the owner can read or write it

#### Scenario: Old jobs
- **WHEN** a finished job is older than 30 days
- **THEN** its record is removed, and unfinished jobs are kept
