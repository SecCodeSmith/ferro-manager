# Spec Delta

## Purpose

Defines how a person moves the cursor to a name by typing it.

## ADDED Requirements

### Requirement: Jump to a name

After Ctrl+S, letters SHALL be a text for searching, shown at the active panel, and SHALL NOT reach the command line. The cursor SHALL go to the first name that starts with the text, or else contains it. Large and small letters SHALL be the same.

#### Scenario: Jump while typing
- **WHEN** the person presses Ctrl+S and types the beginning or another part of a name
- **THEN** the cursor is on that name, the text is shown, and the command line stays empty

#### Scenario: No name fits
- **WHEN** the person types a letter and no name fits any more
- **THEN** the text does not grow, and the cursor stays

#### Scenario: Other hits
- **WHEN** several names fit and the person presses Ctrl+S, Down or Up
- **THEN** the cursor goes to the next or the previous name that fits, and after the last one to the first

#### Scenario: Shorten the text
- **WHEN** the person presses Backspace
- **THEN** the last letter is gone, and the cursor is on the first name that fits the rest

### Requirement: End the jump

Enter SHALL end the jump and open the item. Escape SHALL only end it. Any other key and the mouse SHALL end it and do their normal work from the found item on.

#### Scenario: Open the found item
- **WHEN** the person presses Enter after the letters
- **THEN** the item with the cursor opens

#### Scenario: Another key ends the jump
- **WHEN** the person presses a key such as F5 or Tab after the letters
- **THEN** the key does its normal work, and letters belong to the command line again
