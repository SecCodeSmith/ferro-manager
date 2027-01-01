# Spec Delta

## Purpose

Defines what a person can write after the name of the program.

## ADDED Requirements

### Requirement: Texts without a window

Both apps SHALL print their help, version, licence and release notes without opening a window or a screen.

#### Scenario: Ask for help
- **WHEN** the person starts an app with `--help`
- **THEN** it prints every option with what it does, and ends without an error

#### Scenario: Wrong option
- **WHEN** an option is unknown, lacks its value, or there are more than two folders
- **THEN** the app names the problem, points to `--help` and ends with the code 2

### Requirement: Places at the start

Both apps SHALL open the given folders and server. They MUST NOT take a password as an argument.

#### Scenario: Folders at the start
- **WHEN** one or two folders are given
- **THEN** the left panel shows the first and the right panel the second, also if one of them does not exist

#### Scenario: Saved connection at the start
- **WHEN** `--connect` has the name or the address of a saved connection
- **THEN** the app connects to it

#### Scenario: New address at the start
- **WHEN** `--connect` has another address
- **THEN** the form for an SSH link appears with this address, and nothing is sent before the person confirms it
