# Spec Delta

## Purpose

Defines how items on a server get a new name and how folders are created there.

## ADDED Requirements

### Requirement: Rename on a server

Ferro SHALL give one item on a server another name in its folder. It MUST NOT replace another item, and a name with a slash MUST be refused.

#### Scenario: Rename on a server
- **WHEN** the person presses F2 on a file, a folder or a link of a server and enters a free name
- **THEN** the item has this name, and the cursor is on it

#### Scenario: New name is in use on a server
- **WHEN** another item has the name, even a link that leads nowhere
- **THEN** nothing changes, and the form stays with the reason

### Requirement: New folder on a server

Ferro SHALL create a folder on a server, with the permissions that the server gives to new folders.

#### Scenario: New folder on a server
- **WHEN** the person presses F7 and enters a free name
- **THEN** the folder is there, and the cursor is on it
