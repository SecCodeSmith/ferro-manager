# Spec Delta

## Purpose

Defines how items move when a server is involved, without losing data.

## ADDED Requirements

### Requirement: Move with a server

Ferro SHALL move files and folders between this computer and a server, and on a server.

#### Scenario: Move to a server and back
- **WHEN** a folder is moved to a server and back
- **THEN** each time everything is in the new place and nothing is left in the old one

#### Scenario: Move on the same server
- **WHEN** source and target are on the same server
- **THEN** the items get a new path without being copied, and a folder with the same name is merged

#### Scenario: Move to another disk of the server
- **WHEN** the server cannot rename to the target
- **THEN** the items are copied and then removed

#### Scenario: Name is in use where an item moves to
- **WHEN** the target has a file with this name
- **THEN** skip leaves the original, and keep both and replace move it

### Requirement: An original is never the last one

Ferro MUST NOT remove an original before its copy is complete and was seen in the new place.

#### Scenario: Source and target are the same item
- **WHEN** both paths lead to the same file or folder
- **THEN** nothing is lost, and the item is reported

#### Scenario: Original cannot be removed
- **WHEN** the folder of the original is protected
- **THEN** both are there, and the item is reported

#### Scenario: Cancel a move
- **WHEN** a move is cancelled
- **THEN** every file is in exactly one place

#### Scenario: Ferro is killed during a move
- **WHEN** the process is killed at any moment
- **THEN** every file is complete in at least one place
