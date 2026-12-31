# Spec Delta

## Purpose

Defines the windows for the settings and what they change.

## ADDED Requirements

### Requirement: Settings can be used with the keyboard

Space SHALL change a check box, Enter SHALL save and Escape SHALL close the window without a change.

#### Scenario: Enter on a check box
- **WHEN** the focus is on a check box and Enter is pressed
- **THEN** the settings are saved and the check box is not changed

### Requirement: Confirmation can be chosen

Ferro SHALL ask before copy, move, trash and closing if the person wants it. Permanent delete MUST always ask.

#### Scenario: Ask before a copy
- **WHEN** the question before copying is on and F5 is pressed
- **THEN** nothing is copied until the person agrees
