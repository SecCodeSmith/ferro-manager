# Spec Delta

## Purpose

Defines what a person can choose in Ferro and how the choices are kept.

## ADDED Requirements

### Requirement: Settings are kept safely

Ferro SHALL use a changed setting at once and keep it for the next start. A file that cannot be understood MUST NOT be overwritten.

#### Scenario: Settings are kept
- **WHEN** settings are saved and read again
- **THEN** they are the same

#### Scenario: Two windows of Ferro
- **WHEN** a second Ferro is open, a favourite is added in one and the other changes a setting or closes
- **THEN** the favourite stays

#### Scenario: Settings of another version
- **WHEN** the file lacks a setting or has an unknown one
- **THEN** the default value is used, or the unknown one is ignored

#### Scenario: Damaged settings
- **WHEN** the file cannot be understood
- **THEN** default values are used, the person is told, and the file stays as it is

### Requirement: Colours like the system

Both apps SHALL be dark if the system is dark, and follow a change while they are open, unless the person chose light or dark in the settings of Ferro.

#### Scenario: The system is dark
- **WHEN** the system is dark and the person chose nothing in Ferro
- **THEN** Ferro is dark

#### Scenario: Choose the colours
- **WHEN** the person chooses light or dark in Ferro
- **THEN** Ferro keeps them, whatever the system has

### Requirement: About Ferro
Both apps SHALL show their version, licence and release notes without a network.

#### Scenario: About Ferro
- **WHEN** the person presses F1 and chooses About Ferro, or F9, S, A
- **THEN** the version and the release notes appear, and the licence is one step away

#### Scenario: Version, licence and notes
- **WHEN** Ferro is built
- **THEN** it contains the licence and the notes of its own version
