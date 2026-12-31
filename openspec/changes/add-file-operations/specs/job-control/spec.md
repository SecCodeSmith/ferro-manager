# Spec Delta

## Purpose

Defines how file jobs are planned, run, watched, paused and cancelled, so that an interface built on the library never freezes and never hides a failure.

## ADDED Requirements

### Requirement: A job is planned before it changes anything

A job SHALL first produce a plan with the items, total size, known conflicts and missing permissions. Planning MUST NOT change any file.

#### Scenario: Plan a folder copy
- **WHEN** a folder copy is planned
- **THEN** the plan lists the number of files, total size and conflicts
- **AND** source and target are unchanged

#### Scenario: Not enough space
- **WHEN** the planned size is larger than the free space of the target
- **THEN** the plan warns about it before the job starts

### Requirement: Jobs do not block the caller

Starting a job SHALL return at once, and progress MUST be available while the job runs.

#### Scenario: Large file
- **WHEN** a file larger than 1 GB is being copied
- **THEN** progress with the finished bytes is reported at least twice a second

#### Scenario: Interface stops reading progress
- **WHEN** the caller stops reading progress messages
- **THEN** the job continues and memory use does not keep growing

### Requirement: Jobs can be paused and cancelled

A running job SHALL react to pause and cancel within one second while storage responds, including in the middle of a large file.

#### Scenario: Pause and continue
- **WHEN** a job is paused and then continued
- **THEN** it finishes with the same result as without the pause

#### Scenario: Cancel
- **WHEN** a job is cancelled
- **THEN** finished files stay, the unfinished file is removed, and the result lists what was and was not done

### Requirement: One failed item does not stop the job

An error on one item SHALL be recorded with its path and reason, and the job MUST continue with the remaining items.

#### Scenario: One file cannot be read
- **WHEN** one of ten files has no read permission
- **THEN** nine files are copied and the tenth is reported with a permission error

#### Scenario: Target folder cannot be written
- **WHEN** the target folder has no write permission
- **THEN** the problem is reported before any item is processed and nothing is changed

### Requirement: A full disk pauses the job

When the target runs out of space, the job SHALL pause and tell the caller, and MUST NOT continue failing file after file.

#### Scenario: Space is freed
- **WHEN** a job is paused by a full disk, space is freed and the job is continued
- **THEN** the job finishes completely

### Requirement: Items are checked again before each step

Before a step changes an item, its type, size, modification time and identity SHALL be compared with the plan. A difference MUST be reported and not ignored.

#### Scenario: Source was replaced after planning
- **WHEN** a planned source file is replaced by a different file before its turn
- **THEN** the item is not processed and is reported as changed

### Requirement: The result is complete

A finished job SHALL report every item as done, skipped or failed, with a reason for each item that was not done.

#### Scenario: Mixed result
- **WHEN** a job has finished, skipped and failed items
- **THEN** the three counts add up to the number of planned items
