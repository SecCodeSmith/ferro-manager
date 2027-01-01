# Spec Delta

## Purpose

Defines how files on a server are viewed and edited without losing anybody's changes.

## ADDED Requirements

### Requirement: View on a server

Ferro SHALL show a file of a server like a file on this computer.

#### Scenario: View a file on a server
- **WHEN** the person presses F3 on a file of a server
- **THEN** its text is shown

#### Scenario: Not a file on a server
- **WHEN** the item is a folder or a pipe, or does not exist any more
- **THEN** no program starts, and Ferro says why

### Requirement: Edit on a server

Ferro SHALL give the editor a private copy, and SHALL save every new version on the server. Owner and permissions MUST stay, and a link MUST stay a link.

#### Scenario: Save an edited file
- **WHEN** the editor saved the file
- **THEN** the server has the new content in the same file, and nothing else is left there

#### Scenario: Folder or owner is protected
- **WHEN** a new file cannot be created there, or cannot have the same owner
- **THEN** the content is written into the existing file, which keeps its owner

### Requirement: No change is lost

Ferro MUST NOT replace a version that it has not read without asking. It MUST keep the copy until its changes are on the server.

#### Scenario: File was changed on the server meanwhile
- **WHEN** somebody else changed or removed the file since it was opened
- **THEN** nothing is replaced, and Ferro offers another name, replace, and not now

#### Scenario: Connection is lost while editing
- **WHEN** the connection is gone when the file is saved
- **THEN** the copy stays, and it is saved after connecting to this server again

#### Scenario: The copy is cleaned up
- **WHEN** the file is closed in Ferro and the server has every change
- **THEN** the copy is removed from this computer

### Requirement: Closing asks about open files

The desktop app SHALL ask before it closes while an editor may have a file of a server open.

#### Scenario: Window is closed while a file is open
- **WHEN** the person closes the window after opening a file of a server for editing
- **THEN** Ferro names the file and offers to save and close, to close without saving, and to stay open
