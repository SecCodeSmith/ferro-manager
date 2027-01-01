# Spec Delta

## Purpose

Defines how items on a server are deleted.

## ADDED Requirements

### Requirement: Delete on a server

Ferro SHALL delete items on a server only after a question with the exact number of items. The question MUST start on the choice that changes nothing.

#### Scenario: Delete on a server
- **WHEN** the person confirms the number
- **THEN** these items are removed, with everything inside the folders

#### Scenario: No trash on a server
- **WHEN** the person presses the key for the trash on a server
- **THEN** Ferro says that a server has no trash, and asks for a permanent delete

#### Scenario: Links are not followed
- **WHEN** a link leads to something else
- **THEN** only the link is removed

#### Scenario: Something new appears after the question
- **WHEN** a folder has a new item that was not counted
- **THEN** the item and its folder stay

#### Scenario: Item cannot be deleted
- **WHEN** the server refuses to remove an item
- **THEN** it is reported with the reason, and its folder stays

#### Scenario: Cancel a delete
- **WHEN** a delete is cancelled
- **THEN** the rest stays, and Ferro says how much was deleted
