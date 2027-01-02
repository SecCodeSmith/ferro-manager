## ADDED Requirements

### Requirement: File work with the keyboard
The console app SHALL copy, move, trash and delete with the same keys, questions and safety as the desktop app.

#### Scenario: Copy with the keyboard
- **WHEN** the person selects files with Space or Insert and presses F5
- **THEN** the files are copied to the folder of the other panel
- **AND** the selection is empty

#### Scenario: Space selects
- **WHEN** the person presses Space and the command line is empty
- **THEN** the item is selected or not, like with Insert
- **AND** in a command Space is a letter

#### Scenario: A name is in use
- **WHEN** a copied file has the name of an existing one
- **THEN** the app shows size and time of both and asks what to do
- **AND** nothing is overwritten before the answer

#### Scenario: The answer for all conflicts
- **WHEN** the person marks the answer for all conflicts
- **THEN** no further conflict of this job asks

#### Scenario: Delete permanently
- **WHEN** the person presses Shift+Delete
- **THEN** the app asks first, and Cancel is chosen

### Requirement: Menus without a mouse
Every function SHALL be reachable with F9 and letters. A mouse MUST NOT be needed.

#### Scenario: Menus with letters
- **WHEN** the person presses F9, the letter of a menu and the letter of an entry
- **THEN** the entry starts

#### Scenario: Every entry works
- **WHEN** any entry of any menu is chosen
- **THEN** it does what its name says or explains why it cannot

#### Scenario: Use the mouse
- **WHEN** the terminal reports a click on an entry, a menu or a button
- **THEN** it works like the keys

### Requirement: Command line
Letters typed in a panel SHALL go to the command line.

#### Scenario: Type a command
- **WHEN** the person types `cd ..` and presses Enter
- **THEN** the active panel shows the folder above

#### Scenario: Pasted text
- **WHEN** text with line breaks is pasted
- **THEN** it stands in one line and nothing runs before Enter

### Requirement: Familiar order
The screen SHALL have the order of the classic two-panel file managers: menus at the top, panels with columns, the item with the cursor, the command line, and the keys F1 to F10 at the bottom.

#### Scenario: Order of the screen
- **WHEN** the app starts
- **THEN** the first line has the names of all menus and the key F9
- **AND** below each list stands the whole name of the item with the cursor
- **AND** the last line has ten numbered keys, and a key without a function has no name

### Requirement: Safe display
The app MUST NOT send control characters from file names to the terminal, and SHALL stay usable in a small one.

#### Scenario: Names with control characters
- **WHEN** a file name contains control characters
- **THEN** each is shown as `?`

#### Scenario: Small terminal
- **WHEN** the terminal has 80 columns and 24 rows, or fewer
- **THEN** the app does not stop, and with 80 columns every menu and key is still there

### Requirement: Folders and jobs stay correct
The app SHALL show changes by other programs and MUST NOT leave a running job without asking.

#### Scenario: Changes of other programs
- **WHEN** another program creates a file in a shown folder
- **THEN** the file appears without a key

#### Scenario: Work that does not stop
- **WHEN** work of a function hangs, for example on a dead network, and the person presses Escape twice
- **THEN** its window closes, and Ferro can be closed too

#### Scenario: Close during a job
- **WHEN** the person exits while a job runs
- **THEN** the app asks, and cancels and cleans up the job before it ends
