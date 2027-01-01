# Spec Delta

## Purpose

Defines how a person looks into a file and changes it.

## ADDED Requirements

### Requirement: View

F3 SHALL show the selected file without changing it. The console app uses the viewer of the person, and the desktop app has a window of its own.

#### Scenario: View in the terminal
- **WHEN** the person presses F3 on a file
- **THEN** the program in `PAGER` shows it, or `less` if there is none

#### Scenario: Large text
- **WHEN** a text in the desktop app is larger than 1 MB
- **THEN** its beginning is shown, and the window says so

#### Scenario: Not a text
- **WHEN** the desktop app shall view a file that is not a text
- **THEN** it says so, and nothing strange is shown

### Requirement: Edit

F4 SHALL open the selected file in the text editor of the person. Ferro has no editor of its own.

#### Scenario: Edit in the terminal
- **WHEN** the person presses F4 on a file
- **THEN** the program in `VISUAL` or `EDITOR` opens it, or the first usual editor that is installed

### Requirement: Only files

Viewing and editing MUST work only with files. Files on a server are defined in `server-edit`.

#### Scenario: Not a file
- **WHEN** a folder or a pipe is selected
- **THEN** no program starts, and Ferro says why
