# Spec Delta

## Purpose

Defines how a person finds files by name and content.

## ADDED Requirements

### Requirement: Looking for files

Ferro SHALL look for items from the folder of the active panel downwards, on this computer and on servers. It SHALL work behind a window that tells how many folders were searched and how many items were found.

#### Scenario: Find by name
- **WHEN** the person enters a pattern such as `*.jpg`, or a word without `*` and `?`
- **THEN** the items are listed whose whole name fits the pattern, or whose name contains the word, and without a name all items fit

#### Scenario: Find by content
- **WHEN** the person also enters a text
- **THEN** only text files are listed that contain it, and large and small letters from A to Z are the same

#### Scenario: Files that are not text
- **WHEN** the beginning of a file has a zero byte
- **THEN** a search for a text leaves the file out without reading the rest

#### Scenario: Hidden items in a search
- **WHEN** the check for hidden files is off
- **THEN** hidden items are not listed and hidden folders are not searched

#### Scenario: Search on a server
- **WHEN** the active panel shows a folder on a server
- **THEN** names and texts are found there

### Requirement: A search is safe and ends

A search MUST NOT follow links or open pipes and devices. It SHALL leave out the folders of the types `proc` and `sysfs` on Linux, unless it starts in one.

#### Scenario: Links in a search
- **WHEN** a folder has a link to a folder above it
- **THEN** the link itself can be found, and the search does not go through it

#### Scenario: System folders in a search
- **WHEN** a search starts in `/` on Linux
- **THEN** `/proc` and `/sys` are not searched

#### Scenario: Folders that cannot be searched
- **WHEN** some folders or files cannot be opened
- **THEN** the search goes on, and the results say how many there were

#### Scenario: Stop a search
- **WHEN** the person stops a search
- **THEN** it ends soon and shows what was found so far

#### Scenario: Too many results
- **WHEN** 500 items were found
- **THEN** the search ends, and the results say that there can be more

#### Scenario: Connection is lost in a search
- **WHEN** the connection to the server breaks
- **THEN** the search ends, says so, and shows what was found so far

### Requirement: Using the results

The results SHALL show the path of each item below the start, and its size or kind.

#### Scenario: Go to a found item
- **WHEN** the person chooses an item and presses **Go to**
- **THEN** the active panel shows its folder with the cursor on the item

#### Scenario: Go to a hidden item
- **WHEN** the item is hidden and the panel does not show hidden files
- **THEN** Ferro says so, and offers to open the folder

#### Scenario: Search again
- **WHEN** the person presses **New search** in the results
- **THEN** the form has the earlier values
