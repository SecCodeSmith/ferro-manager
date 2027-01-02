# Spec Delta

## Purpose

Defines how Tab completes names in the command line.

## ADDED Requirements

### Requirement: Tab completes

With text in the command line, Tab SHALL complete the word before the cursor: the first word of a command from the programs in `PATH` or from a written path, other words from files and folders, seen from the folder of the panel. After `cd` only folders SHALL be used. `~` is the home folder.

#### Scenario: One name fits
- **WHEN** exactly one name begins with the word
- **THEN** it is completed, with a space after a file and a separator after a folder

#### Scenario: A folder with the name of the home folder
- **WHEN** Tab completes an item of the panel whose name is `~`, also if it was typed in quotes
- **THEN** the line has a path that begins with `./`, so that the command never means the home folder

#### Scenario: Several names fit
- **WHEN** more than one name begins with the word
- **THEN** the common beginning is completed, and the names and their number are shown

#### Scenario: No name fits
- **WHEN** no name begins with the word
- **THEN** the line stays as it is, and this is said

#### Scenario: Complete a program
- **WHEN** the word is the first one of a command
- **THEN** it is completed from programs, and with a separator in it from programs and folders of that path

#### Scenario: Complete a folder for cd
- **WHEN** the command is `cd`
- **THEN** only folders are used, also if the name has spaces without quotes

#### Scenario: Complete in the home folder
- **WHEN** the word begins with `~`
- **THEN** names in the home folder are used, and the shell still understands the word

### Requirement: Words for the shell

A completed word SHALL mean exactly the chosen name to the shell. Words that begin with a quote or have escapes SHALL be completed too. Names that cannot be typed MUST NOT be offered.

#### Scenario: Names with spaces and quotes
- **WHEN** a completed name has characters with a meaning for the shell
- **THEN** it is quoted, and Tab can go on inside the quotes

#### Scenario: Names that cannot be typed
- **WHEN** a name has control characters
- **THEN** it is not offered

### Requirement: Tab stays quick and clear

Tab SHALL wait only a moment for slow folders. With an empty command line it SHALL go to the other panel, and Shift+Tab SHALL always do that.

#### Scenario: Tab with and without text
- **WHEN** the person presses Tab
- **THEN** it completes if there is text in the command line, and changes the panel otherwise

#### Scenario: A slow folder
- **WHEN** a folder does not answer in time
- **THEN** the line stays as it is, and this is said

#### Scenario: Complete on a server
- **WHEN** the panel shows a server
- **THEN** `cd` is completed with the folders that the panel shows, and nothing else is completed
