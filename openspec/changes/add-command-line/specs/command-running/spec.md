# Spec Delta

## Purpose

Defines what a line means and how commands run and end.

## ADDED Requirements

### Requirement: cd belongs to the panel

`cd` with a folder, `~`, `-` or nothing SHALL move the active panel. A line that does more than `cd` MUST go to the shell unchanged.

#### Scenario: Change the folder
- **WHEN** `cd` is used with a relative, absolute, quoted or missing folder
- **THEN** the panel shows the folder that a shell would choose

### Requirement: Commands run and can be stopped

Other lines SHALL run in the shell of the person, in the folder of the active panel. Stopping MUST include all programs that the command started.

#### Scenario: Run a command
- **WHEN** a command writes output and fails
- **THEN** output, errors and the error number are shown

#### Scenario: A command that wants input
- **WHEN** a command reads input
- **THEN** it gets none and does not wait

#### Scenario: Stop a command
- **WHEN** a command is stopped
- **THEN** its programs end, by force the second time

#### Scenario: A program in the background
- **WHEN** a command ends but leaves a program in the background
- **THEN** the command counts as ended
