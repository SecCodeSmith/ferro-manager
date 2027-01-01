# Spec Delta

## Purpose

Defines what Ferro does on Windows where it differs from Linux.

## ADDED Requirements

### Requirement: The same promise on Windows

Ferro SHALL keep every promise of the file jobs on Windows too. A file MUST never be replaced, lost or changed without an answer of the person.

#### Scenario: Killed in the middle on Windows
- **WHEN** Ferro is killed at any step of a job
- **THEN** every item is complete in its old or its new place, and the job can be continued

#### Scenario: Names that differ only in case
- **WHEN** a person renames `a.txt` to `A.txt`
- **THEN** the item gets the new name, without a question

#### Scenario: Junction in a folder
- **WHEN** a folder that is deleted has a junction or a link to another folder
- **THEN** only the junction is removed

#### Scenario: File in use
- **WHEN** another program keeps a file open and does not share it
- **THEN** the item is reported with the reason, and the others continue

#### Scenario: Long paths
- **WHEN** a path is longer than 260 characters
- **THEN** the jobs work as with a short one

### Requirement: Recycle Bin

Ferro SHALL use the Recycle Bin of Windows as the trash.

#### Scenario: Move to the Recycle Bin
- **WHEN** a person moves an item to the trash
- **THEN** it is in the Recycle Bin, and both Windows and Ferro can restore it to its place

#### Scenario: Drive without a Recycle Bin
- **WHEN** the drive has no Recycle Bin
- **THEN** nothing is deleted, and Ferro says that there is no trash

### Requirement: Names from servers

Ferro SHALL not write an item from a server whose name Windows cannot store or would read as another place.

#### Scenario: Name that Windows cannot store
- **WHEN** a server has an item called `a:b` or `CON` and it is copied to Windows
- **THEN** it is reported and skipped, and the others are copied

#### Scenario: Name that leads to another folder
- **WHEN** a server sends a name with `\`, `/` or `..` in it
- **THEN** nothing is written outside the target folder

### Requirement: Installer

A release SHALL have an installer for Windows, built with open source tools.

#### Scenario: Install on Windows
- **WHEN** a person runs the installer
- **THEN** both apps work without other downloads, and the desktop app is in the Start menu

#### Scenario: Uninstall on Windows
- **WHEN** a person uninstalls Ferro
- **THEN** the programs are gone, and settings and the history of jobs stay
