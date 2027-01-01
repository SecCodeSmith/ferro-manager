# Spec Delta

## Purpose

Defines how other programs on this computer use the files of a server through the connection of Ferro.

## ADDED Requirements

### Requirement: Off until the person wants it

Ferro MUST NOT share a server before the person switched sharing on in the settings or started Ferro with `--share`.

#### Scenario: Sharing is off
- **WHEN** sharing is off and the person maps a drive, opens a folder of a server in VS Code or plays a video of a server
- **THEN** nothing is shared, and Ferro tells where to switch it on

#### Scenario: Switch sharing off
- **WHEN** the person switches sharing off
- **THEN** the drives are removed and no program can reach the servers through Ferro any more

### Requirement: VS Code without its own connection

Ferro SHALL let VS Code open a folder of a server through the connection that Ferro already has. It MUST ask before it adds something to VS Code.

#### Scenario: Open a folder in VS Code
- **WHEN** the person opens a folder of a server in VS Code
- **THEN** VS Code shows its files, without another login

#### Scenario: Save in VS Code
- **WHEN** the person saves a file in VS Code
- **THEN** the file on the server has the new content and keeps its permissions

#### Scenario: Share every server
- **WHEN** Ferro was started with `--share` and a server is opened
- **THEN** VS Code can use it at once

### Requirement: Nothing half written

Ferro MUST NOT change a file on a server before it has the complete new content.

#### Scenario: The sender breaks off
- **WHEN** a program stops while it sends a file
- **THEN** the file on the server stays as it was

### Requirement: Only this person

Ferro MUST NOT answer web pages, other people or other computers. It SHALL stop sharing a server when its connection is closed.

#### Scenario: A web page tries
- **WHEN** a request has a wrong secret or comes from a web page
- **THEN** Ferro refuses it

#### Scenario: Another person on the same computer
- **WHEN** another person on a Linux computer connects to Ferro
- **THEN** Ferro refuses them, even with the right address

#### Scenario: Close the connection
- **WHEN** the person closes the connection to a server
- **THEN** no program can reach its files through Ferro any more

#### Scenario: The connection is lost
- **WHEN** the connection breaks and the person opens the server again
- **THEN** the same addresses work again
