# Spec Delta

## Purpose

Defines how a person sees what folders hold.

## ADDED Requirements

### Requirement: Counting folders

Ferro SHALL add up the sizes of all files in a folder and below it, hidden ones too, on this computer and on servers. It MUST NOT follow links, and it SHALL leave out the same system folders as a search.

#### Scenario: A changed folder
- **WHEN** the time of a counted folder changes
- **THEN** the panel does not show its old size any more

#### Scenario: Size of selected folders
- **WHEN** folders are selected, or the cursor is on one
- **THEN** the panel shows their sizes, and a note tells the total

#### Scenario: Size of all folders
- **WHEN** nothing is selected and the cursor is on the row for the folder above
- **THEN** all shown folders are counted

#### Scenario: Nothing to count
- **WHEN** only files or links are selected, or there are no folders
- **THEN** a note says what to do

#### Scenario: Links in a counted folder
- **WHEN** a folder has links
- **THEN** neither the links nor what they lead to is counted

#### Scenario: One file with several names
- **WHEN** a file on Linux has several names in the counted folders
- **THEN** it counts once in each folder, and once in the total

#### Scenario: Count folders on a server
- **WHEN** the panel shows a folder on a server
- **THEN** its folders are counted there

#### Scenario: Stop counting
- **WHEN** the person stops before the end
- **THEN** the sizes of finished folders are shown, and the note says how many there are

#### Scenario: Folders that cannot be counted
- **WHEN** some folders below cannot be opened
- **THEN** the rest is counted, and the note says how many are missing. A folder that cannot be opened itself gets no size

### Requirement: Sizes in the panel

Sizes SHALL stay until another folder is opened or the folder is counted again.

#### Scenario: Sizes after reading again
- **WHEN** the panel reads the same folder again
- **THEN** the sizes are still there

#### Scenario: Sort folders by size
- **WHEN** the panel is sorted by size
- **THEN** counted folders are in the order of their sizes, and the others count as empty
