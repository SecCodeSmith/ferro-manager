# Spec Delta

## Purpose

Defines how a person gives commands other keys.

## ADDED Requirements

### Requirement: Own keys

Every command of the menus SHALL be able to have another key, or none. Both apps SHALL use a changed key at once and after the next start, and show it wherever they show keys.

#### Scenario: A command gets another key
- **WHEN** the person chooses a new key for a command
- **THEN** the new key runs the command, and the old one is free for another command

#### Scenario: A command without a key
- **WHEN** the person removes the keys of a command
- **THEN** no key runs it, and it stays in the menus

#### Scenario: Changing a key in the window
- **WHEN** the person presses F9, S, Y, chooses a command and presses a new key
- **THEN** the key works at once, is saved, and the menus show it

### Requirement: Ferro stays usable

Ferro MUST NOT accept a key that another command has or that is needed for the menus, moving, writing or the terminal. It SHALL say why.

#### Scenario: A key that is in use or needed
- **WHEN** the person presses such a key as the new one
- **THEN** nothing changes, and the reason is shown

#### Scenario: Keys written by hand
- **WHEN** the settings file has a key or a command that is not possible
- **THEN** only that one is ignored, and the person is told

#### Scenario: Keys while writing
- **WHEN** the person edits a command and presses a key that edits text
- **THEN** the text changes, and no file does
