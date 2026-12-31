# Spec Delta

## Purpose

Defines how Ferro deletes files, so that the normal delete can always be reversed and a permanent delete can never happen by accident.

## ADDED Requirements

### Requirement: Delete means trash

The normal delete operation SHALL move items to the trash defined by the freedesktop.org Trash specification, so other desktop programs can show and restore them.

#### Scenario: File in the home folder
- **WHEN** a file in the home file system is deleted
- **THEN** it is in the user's home trash with its original path and deletion time

#### Scenario: File on another file system
- **WHEN** a file on a mounted disk is deleted
- **THEN** it is moved to that disk's own trash without copying its content

#### Scenario: Name already exists in trash
- **WHEN** two files with the same name are deleted
- **THEN** both can be restored separately

#### Scenario: Symbolic link
- **WHEN** a symbolic link is deleted
- **THEN** the link is moved to trash and its target is untouched

### Requirement: No silent permanent delete

If an item cannot be moved to trash, it SHALL stay in place and be reported. The operation MUST NOT delete it permanently instead.

#### Scenario: No usable trash
- **WHEN** a file is deleted on a file system where no trash can be created
- **THEN** the file stays in place and the caller is told that trash is unavailable

#### Scenario: Unsafe shared trash
- **WHEN** the shared trash folder of a disk is a symbolic link or lacks the sticky bit
- **THEN** it is not used

### Requirement: Restore returns items to their place

Restoring SHALL move an item from trash to its original path and MUST NOT overwrite an item that now uses that path.

#### Scenario: Original place is free
- **WHEN** an item is restored
- **THEN** it is at its original path and no longer in trash

#### Scenario: Original folder is gone
- **WHEN** an item is restored and its original folder no longer exists
- **THEN** the folder is created again

#### Scenario: Original place is taken
- **WHEN** an item is restored and another item has its original path
- **THEN** both items are unchanged and the job asks for a decision

### Requirement: Permanent delete is separate

Permanent delete SHALL be a different operation from normal delete. It MUST require a confirmation that states the number of items and MUST NOT follow symbolic links.

#### Scenario: Confirmation is missing
- **WHEN** permanent delete is requested without a matching confirmation
- **THEN** nothing is deleted

#### Scenario: Folder contains a link to another folder
- **WHEN** a folder with a symbolic link to an outside folder is permanently deleted
- **THEN** the link is removed and the outside folder is untouched

#### Scenario: Content changed after confirmation
- **WHEN** the number of items differs from the confirmed number
- **THEN** nothing is deleted and a new confirmation is needed
