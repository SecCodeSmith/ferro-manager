# Spec Delta

## ADDED Requirements

### Requirement: Many small files are copied together

A copy of many small files SHALL NOT wait for the disk separately for each step of each file. Every other rule for a copied file MUST hold for each file of a group.

#### Scenario: Many small files
- **WHEN** 40 small files in several folders are copied
- **THEN** all copies have the content and details of their sources
- **AND** the journal was written fewer times than there are files

#### Scenario: One file of a group has a difficulty
- **WHEN** one of many small files has a name that is in use, or cannot be copied
- **THEN** that file is asked about or reported like a file that is copied alone
- **AND** all other files are copied
