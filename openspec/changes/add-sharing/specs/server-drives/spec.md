# Spec Delta

## Purpose

Defines how a folder of a server becomes a drive.

## ADDED Requirements

### Requirement: Map a folder

Ferro SHALL make the shown folder of a server a drive, tell where it is, and remove it when the person unmaps it, closes the connection or closes Ferro.

#### Scenario: Use the drive
- **WHEN** a program reads, writes, renames or deletes files on the drive
- **THEN** the same happens on the server

#### Scenario: Nothing to map
- **WHEN** no panel shows a folder of a server
- **THEN** Ferro tells to open one first
