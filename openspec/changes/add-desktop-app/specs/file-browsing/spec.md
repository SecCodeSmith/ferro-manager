# Spec Delta

## Purpose

Defines how Ferro shows folders in two panels, so that a person always knows where files come from and where they go.

## ADDED Requirements

### Requirement: Two panels with one active

The window SHALL show two folders side by side and MUST mark one of them as active. The active panel is the source of a job and the other one is its target.

#### Scenario: Switch the panel
- **WHEN** Tab is pressed
- **THEN** the other panel becomes active and has the keyboard focus

### Requirement: Folders are read without freezing

Reading a folder SHALL NOT block the window. A folder that cannot be read MUST be reported in its panel.

#### Scenario: Folder without permission
- **WHEN** a folder without read permission is opened
- **THEN** the panel says that permission is missing, and going back still works

#### Scenario: Folder changes on disk
- **WHEN** another program adds a file to a visible folder
- **THEN** the file appears without a manual refresh and the selection stays

### Requirement: Every name can be shown and used

Names that are not valid UTF-8 SHALL be shown with replacement characters and MUST stay usable in jobs.

#### Scenario: Name is not valid UTF-8
- **WHEN** a file whose name contains the byte `0xFF` is selected and copied
- **THEN** the job receives the exact name

### Requirement: Folders come first

Items SHALL be sorted by name, size or modification time, and folders MUST stay above files in every order.

#### Scenario: Sort by size
- **WHEN** the size heading is chosen
- **THEN** files are sorted by size and folders are still at the top

#### Scenario: Numbers in names
- **WHEN** a folder contains `file 2` and `file 10`
- **THEN** `file 2` comes first

### Requirement: Hidden files are hidden

Names that start with a dot SHALL be hidden until the person asks for them.

#### Scenario: Show hidden files
- **WHEN** Ctrl+H is pressed
- **THEN** hidden files appear in both panels

### Requirement: Way up in the list
The first row SHALL be `..` and lead to the folder above, except in the root folder. A job MUST NOT ever use this row.

#### Scenario: Open the row above
- **WHEN** the person opens the row `..`
- **THEN** the panel shows the folder above, with the cursor on the folder it came from

#### Scenario: Delete everything
- **WHEN** the person selects all rows and deletes them
- **THEN** only the items of this folder are in the question, and never the folder above

### Requirement: Buttons for disks and servers
Above each panel there SHALL be a button for the home folder, the root folder, each mounted disk and each open server. The one that is shown MUST be marked.

#### Scenario: Open server
- **WHEN** a connection opens or closes
- **THEN** its button appears or goes away in both panels

### Requirement: The window can always be closed
The window SHALL show its own buttons for minimizing, maximizing and closing. The theme of the desktop MUST NOT hide them.

#### Scenario: Buttons of the window
- **WHEN** Ferro runs on a desktop with its own theme for window buttons, such as KDE Plasma
- **THEN** the three buttons are visible, on the side that the desktop uses
