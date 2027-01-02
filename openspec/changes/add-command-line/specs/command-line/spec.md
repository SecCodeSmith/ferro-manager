# Spec Delta

## Purpose

Defines the command line and its output in the window.

## ADDED Requirements

### Requirement: Typing begins a command

A letter typed in a panel SHALL go to the command line. The line MUST show the folder in which the command will run.

#### Scenario: Type in a panel
- **WHEN** the letters of a command are typed in a panel
- **THEN** they appear in the command line, and Enter runs it

#### Scenario: Earlier lines
- **WHEN** Up is pressed in the command line
- **THEN** the line before appears. It is kept only until Ferro closes.

#### Scenario: On a server
- **WHEN** the panel shows a server and the line is not `cd`
- **THEN** nothing runs, and a note says why

### Requirement: Closing asks

Ferro SHALL ask before it closes while a command is running.

#### Scenario: Close during a command
- **WHEN** the window is closed while a command runs
- **THEN** the person chooses between keeping it open and stopping the command

#### Scenario: Close while permissions change
- **WHEN** the window is closed while a function works, for example while it changes permissions
- **THEN** the work goes on, and its window says that the person can wait or stop it
