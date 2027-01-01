# Spec Delta

## Purpose

Defines how a person makes links to files and folders.

## ADDED Requirements

### Requirement: Create a link

For one selected item Ferro SHALL make a link in the folder of the other panel. The form SHALL say where. Ferro MUST NOT replace anything. Afterwards both panels SHALL read again.

#### Scenario: A symbolic link
- **WHEN** the person presses Enter in the form for a file or a folder
- **THEN** the other folder has a symbolic link with the same name that leads to the whole path of the item

#### Scenario: A relative link
- **WHEN** the person checks "Relative path"
- **THEN** the link leads there from its own real folder, also if the panel shows a folder through another link

#### Scenario: A hard link
- **WHEN** the person chooses "Hard link" for a file on this computer
- **THEN** both names are the same file, and this choice is not there for folders and on servers

#### Scenario: A free name for a link
- **WHEN** the other panel shows the same folder, or already has the name
- **THEN** the form suggests a free name such as "a.txt link"

#### Scenario: The name of the link is in use
- **WHEN** the person writes a name that is in use, also by a hidden file
- **THEN** nothing is replaced, and the form asks again with the reason

#### Scenario: A link between two computers
- **WHEN** the panels show different computers
- **THEN** Ferro says that a link works only on one computer

#### Scenario: A link on a server
- **WHEN** both panels show the same server
- **THEN** the link is made there, with the whole or the relative path

#### Scenario: No permission for links
- **WHEN** the system does not let the person make the link, as Windows often does
- **THEN** Ferro says the reason in simple words
