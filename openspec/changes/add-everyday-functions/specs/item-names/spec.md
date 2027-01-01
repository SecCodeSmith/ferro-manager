# Spec Delta

## Purpose

Defines how a person creates a folder and gives an item another name.

## ADDED Requirements

### Requirement: Rename

Ferro SHALL give one item another name in the same folder. It MUST NOT replace another item, and the content, the time and the permissions of the item MUST stay.

#### Scenario: Another name
- **WHEN** a file, a folder or a link gets a name that is not in use
- **THEN** only its name changes, and the old name is free

#### Scenario: The new name is in use
- **WHEN** another item has the new name, also a hidden one or a broken link
- **THEN** nothing changes, and the person can choose another name

#### Scenario: The name is taken while the job starts
- **WHEN** another program uses the new name just before the rename
- **THEN** its item is not replaced without a decision

#### Scenario: Undo a rename
- **WHEN** a rename is undone
- **THEN** the item has its old name again, unless another item uses it now

### Requirement: New folder

Ferro SHALL create an empty folder with the usual permissions of the person.

#### Scenario: Create a folder
- **WHEN** the person gives a name that is not in use
- **THEN** the folder exists and is empty

#### Scenario: Undo a new folder
- **WHEN** the new folder is undone
- **THEN** it is removed if it is empty, and kept with everything inside if not

### Requirement: Possible names

Ferro MUST refuse names that cannot be used, before anything changes.

#### Scenario: A name that is not possible
- **WHEN** the name is empty, `.` or `..`, has a slash, or is too long
- **THEN** nothing changes, and the reason is shown

### Requirement: Names with the keyboard

Both apps SHALL have keys and menu entries for this, and put the cursor on the new name.

#### Scenario: Rename with the keyboard
- **WHEN** the person presses F2, changes the name and presses Enter
- **THEN** the item has the new name, and the cursor is on it

#### Scenario: New folder with the keyboard
- **WHEN** the person presses F7, types a name and presses Enter
- **THEN** the folder exists in the active panel, and the cursor is on it

#### Scenario: Several items are selected
- **WHEN** more than one item is selected and the person presses F2, F3 or F4
- **THEN** nothing happens, and Ferro says that it needs one item
