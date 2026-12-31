# Spec Delta

## Purpose

Defines the menu and the windows for connections and keys.

## ADDED Requirements

### Requirement: The menu opens the windows

The windows for connections and keys SHALL open from the menus at the top, see `add-menu-row`.

#### Scenario: Keyboard only
- **WHEN** F9, C and O are pressed
- **THEN** the window with the connections opens

### Requirement: Open connections are visible

The window for opening connections SHALL list all saved connections, show which are open, and MUST let the person show or close them.

#### Scenario: Open a connection
- **WHEN** a connection is chosen and the login works
- **THEN** the active panel shows the first folder on the server, and its path starts with the name of the connection

#### Scenario: Disconnect
- **WHEN** a connection is closed
- **THEN** panels that showed it go back to the home folder on this computer

#### Scenario: Disconnect during a copy
- **WHEN** a connection is closed while it is used by a copy
- **THEN** the person is asked first

### Requirement: The host key question is clear

The interface SHALL show the fingerprint of a new host key and MUST NOT offer to accept a changed one.

#### Scenario: First visit
- **WHEN** the host key is new
- **THEN** its fingerprint is shown, and Escape ends the connection

### Requirement: Commands that a server lacks say so

Move, trash and delete SHALL change nothing while they would affect a server, and the interface MUST say why.

#### Scenario: Delete on a server
- **WHEN** F8 is pressed in a panel that shows a server
- **THEN** nothing is deleted and a note says that this is not possible yet
