# Spec Delta

## Purpose

Makes sure that nobody needs a mouse.

## ADDED Requirements

### Requirement: The keyboard is enough

Every function of Ferro MUST be reachable with the keyboard alone. The mouse SHALL work too, but only as another way.

#### Scenario: Running jobs
- **WHEN** a job runs and Ctrl+P is pressed
- **THEN** it can be paused, continued and cancelled with Tab and Enter

#### Scenario: Selecting in a long folder
- **WHEN** Space or Insert is pressed in a folder with several hundred items
- **THEN** exactly the item with the focus is selected or not

#### Scenario: Marks stay
- **WHEN** items are marked with Space and the person moves on with the arrow keys
- **THEN** the marks stay, and other items can be marked too

#### Scenario: Resting mouse
- **WHEN** a menu opens under a mouse pointer that does not move
- **THEN** the first entry stays selected

### Requirement: Keys can be looked up

F1 SHALL show all keys.

#### Scenario: Forgotten key
- **WHEN** F1 is pressed
- **THEN** a window lists the keys, and Escape closes it
