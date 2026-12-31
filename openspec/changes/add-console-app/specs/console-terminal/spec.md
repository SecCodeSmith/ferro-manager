## ADDED Requirements

### Requirement: Commands have the terminal
A command SHALL run in the folder of the active panel with the whole terminal, and Ferro MUST get the terminal back afterwards.

#### Scenario: Program for the whole screen
- **WHEN** the person runs `vim` or `top`
- **THEN** it works as without Ferro, and the panels return when it ends

#### Scenario: Stop only the command
- **WHEN** the person presses Ctrl+C during a command
- **THEN** the command ends and Ferro stays

### Requirement: Clean end
The app SHALL leave the terminal as it was, and MUST NOT keep running without one.

#### Scenario: Terminal window closed
- **WHEN** the window is closed or the connection to the terminal ends
- **THEN** a running job is cancelled and cleaned up
- **AND** the app ends within about ten seconds
