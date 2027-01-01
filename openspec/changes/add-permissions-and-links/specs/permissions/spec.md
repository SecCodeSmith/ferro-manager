# Spec Delta

## Purpose

Defines how a person sees and changes who may use files and folders, and who owns them.

## ADDED Requirements

### Requirement: The form for permissions

Ferro SHALL show one form for all selected items, on this computer with Linux and on servers. It SHALL have a choice for the owner, the group and everyone else, and fields for the exact number, the owner and the group. It SHALL show the values of now, and say that Ctrl+Z cannot undo the change. Ferro MUST change only what the person sets.

#### Scenario: Permissions with the choices
- **WHEN** the person chooses "read" for everyone else and presses Enter
- **THEN** everyone else can read the item, the other permissions stay, and both panels read again

#### Scenario: Folders with the choices
- **WHEN** the person chooses "read" for a folder
- **THEN** the folder can also be opened

#### Scenario: Permissions with a number
- **WHEN** the person writes `640`, whatever the choices say
- **THEN** the items have exactly these permissions

#### Scenario: Items with different permissions
- **WHEN** the selected items have different values and the person sets only one of them
- **THEN** the form says "different", and the values that were not set stay different

#### Scenario: A number that is not possible
- **WHEN** the person writes `68` or `rw` as the number
- **THEN** nothing changes, and the form stays open with the reason

#### Scenario: Special bits
- **WHEN** an item has setuid, setgid or sticky
- **THEN** they stay with a number of three digits, and change with a number of four digits

#### Scenario: Permissions on Windows
- **WHEN** the person asks for the permissions of a file on a computer with Windows
- **THEN** Ferro says that this works only on servers

### Requirement: Everything inside

If a folder is selected, the form SHALL have a check for everything inside. Folders inside SHALL be possible to open where they can be read. Files inside SHALL stay programs or not. Ferro MUST NOT change or follow links.

#### Scenario: Permissions of everything inside
- **WHEN** the person sets `644` with everything inside
- **THEN** folders have `755`, programs have `755`, and other files have `644`

#### Scenario: Links inside a folder
- **WHEN** a folder has a link to something outside
- **THEN** neither the link nor what it leads to changes

#### Scenario: Taking away the own permission
- **WHEN** the person takes away the permission to read from a folder with everything inside
- **THEN** everything inside is changed as well

#### Scenario: Stopping a change of permissions
- **WHEN** the person stops a long change
- **THEN** it ends soon, and Ferro says how many items were changed

### Requirement: Owner and group

The fields SHALL take names and numbers. Ferro SHALL go on with the other items after an error, and then say how many failed and the first reason in simple words.

#### Scenario: Another owner
- **WHEN** root writes the name or the number of a user or a group
- **THEN** the items belong to them, and a field that was left empty changes nothing

#### Scenario: Nobody has this name
- **WHEN** the person writes a name that nobody has
- **THEN** nothing changes, and the form comes back with the reason and everything that was written

#### Scenario: Some items cannot be changed
- **WHEN** some items belong to somebody else
- **THEN** the other items are changed, and Ferro says how many failed and why

### Requirement: Permissions on servers

The same form SHALL work for items on a server, with the users and groups of the server.

#### Scenario: Permissions on a server
- **WHEN** the person changes permissions, owner or group on a server, also with everything inside
- **THEN** the result is the same as on this computer, and links are not followed
