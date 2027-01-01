# Spec Delta

## Purpose

Defines how Ferro shows the jobs of `ferro-core`, so that a person can start, watch, answer, stop and reverse them.

## ADDED Requirements

### Requirement: Only the library changes files

The interface SHALL change files only through jobs of `ferro-core`.

#### Scenario: Copy the selection
- **WHEN** F5 is pressed with items selected
- **THEN** a copy job starts with these items as sources and the other panel's folder as target

### Requirement: Permanent delete is confirmed with its number

Permanent delete SHALL state the number of items, including those inside folders, and MUST start only after its own button is pressed. The button MUST NOT have the focus at first.

#### Scenario: Escape
- **WHEN** the question is open and Escape is pressed
- **THEN** nothing is deleted

#### Scenario: Content changed after confirmation
- **WHEN** the library reports that the number changed
- **THEN** nothing is deleted and the question appears again with the new number

### Requirement: Jobs stay visible

Every running job SHALL show its progress, pause and cancel. The panels MUST stay usable.

#### Scenario: Pause
- **WHEN** pause is pressed
- **THEN** the job shows that it is paused and offers to continue

#### Scenario: Window is closed during a job
- **WHEN** the window is closed while a job runs
- **THEN** the person is asked whether to cancel the job or keep the window open

### Requirement: Questions show what is at stake

A question about a name that is in use SHALL show size and time of both items, and MUST offer skip, keep both and replace. One answer can be used for all following conflicts of the job.

#### Scenario: Name is already taken
- **WHEN** a job asks about a conflict
- **THEN** both items are shown with size and time, and Escape skips the item

### Requirement: Failures are shown

A job with failed items SHALL show each of them with its path and reason.

#### Scenario: One file cannot be read
- **WHEN** a job ends with a failed item
- **THEN** the interface lists the item and its reason

### Requirement: Jobs can be undone

The interface SHALL offer undo after a job and in the history.

#### Scenario: Undo the last job
- **WHEN** Ctrl+Z is pressed
- **THEN** the newest job that can be undone is reversed

### Requirement: Interrupted jobs are offered

At start, the interface SHALL recover interrupted jobs and MUST offer to continue them or to leave everything as it is.

#### Scenario: Start after a crash
- **WHEN** Ferro starts and an interrupted job exists
- **THEN** its finished and remaining items are shown, and nothing continues without an answer

### Requirement: Readable with every theme

The desktop app SHALL use its own colours with every theme of the desktop.

#### Scenario: The desktop has its own theme
- **WHEN** the theme of the desktop colours texts, such as Breeze on KDE Plasma
- **THEN** every text in Ferro stays readable, also behind an open question
