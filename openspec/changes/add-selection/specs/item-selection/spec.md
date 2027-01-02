# Spec Delta

## Purpose

Defines how a person selects many items at once, shows only some files, and finds what differs between two folders.

## ADDED Requirements

### Requirement: Select by pattern

Ferro SHALL select or unselect all files of the active panel whose names fit a pattern, and folders too if the person wants that. Other items SHALL keep their state. Ferro SHALL say how many items are selected.

#### Scenario: Select by a pattern
- **WHEN** some items are selected, and the person presses + and enters `*.jpg`
- **THEN** the files that fit are selected too, and folders only with the check “Also folders”

#### Scenario: Unselect by a pattern
- **WHEN** the person presses - and enters `*.jpg`
- **THEN** the files that fit are not selected any more, and the others stay selected

#### Scenario: Only the cursor is on an item
- **WHEN** nothing is selected and the person selects by a pattern that does not fit the item with the cursor
- **THEN** that item is not selected

#### Scenario: No pattern
- **WHEN** the person leaves the field for the pattern empty
- **THEN** the form stays open and says what is missing

### Requirement: Invert the selection

Ferro SHALL select the files that are not selected, and unselect the others. Folders SHALL take part only if at least one of them is selected.

#### Scenario: Invert only files
- **WHEN** a file is selected, no folder is, and the person presses *
- **THEN** all other files are selected, and no folder

#### Scenario: Invert folders too
- **WHEN** a folder is selected and the person presses *
- **THEN** the other folders and the files that were not selected are selected

### Requirement: Show only some files

Ferro SHALL show only the files of a panel that fit a pattern, and all folders, until another folder is opened or the pattern is removed. The panel SHALL show the pattern. A job MUST NOT get a file that is hidden by it.

#### Scenario: Filter the files
- **WHEN** the person chooses Filter in the menu of a panel and enters `*.txt`
- **THEN** only the files that fit and the folders are shown, and the form has the pattern the next time

#### Scenario: Hidden files stay out of jobs
- **WHEN** files are selected, a filter hides some of them, and the person copies
- **THEN** only the shown ones are copied

#### Scenario: The filter ends
- **WHEN** the person opens another folder, or enters no pattern
- **THEN** all files are shown

### Requirement: Compare folders

Ferro SHALL select in both panels the items that are missing in the other one, and the files that differ. Folders of both sides SHALL NOT be compared inside. Nothing SHALL be selected after a cancel or if a folder cannot be read.

#### Scenario: Compare by time
- **WHEN** the person compares by name, size and time
- **THEN** missing items are selected, the newer one of two files if their times differ by more than 2 seconds, and both if only their sizes differ

#### Scenario: Compare the content
- **WHEN** the person compares the content
- **THEN** files with different bytes are selected on both sides, whatever their times are

#### Scenario: A server folder that changed
- **WHEN** the comparison finds an item that the panel has not read yet
- **THEN** the panel reads the folder again and selects the item too

#### Scenario: Compare with a server
- **WHEN** one panel shows a folder of a server and the person compares the content
- **THEN** the files of the server are read and compared in the same way

#### Scenario: The folders are the same
- **WHEN** nothing is missing and nothing differs
- **THEN** nothing is selected, and Ferro says that they are the same

#### Scenario: The same folder twice
- **WHEN** both panels show the same folder
- **THEN** Ferro says so and compares nothing

#### Scenario: Compare filtered panels
- **WHEN** one panel has a filter
- **THEN** files that it hides are not selected in the other panel either

#### Scenario: A file cannot be compared
- **WHEN** a file cannot be read, or is a pipe
- **THEN** it is selected on both sides, and Ferro says how many files could not be read

#### Scenario: Cancel a comparison
- **WHEN** the person cancels while files are read
- **THEN** reading ends soon, and the selection stays as it was
