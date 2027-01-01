# Spec Delta

## Purpose

Defines how a person keeps folders and opens them again.

## ADDED Requirements

### Requirement: Favourite folders

Ferro SHALL keep a list of favourite folders with names in the settings, for both apps. A person SHALL be able to open, add and remove them with the keyboard. Removing a favourite MUST NOT change the folder.

#### Scenario: Add a favourite
- **WHEN** the person presses Ctrl+B, chooses "Add this folder" and accepts the name
- **THEN** the folder is in the list, also after the next start

#### Scenario: A favourite that cannot be added
- **WHEN** the name is empty or in use, the folder is in the list already, or it is in an archive
- **THEN** nothing is added, and the reason is shown

#### Scenario: Remove a favourite
- **WHEN** the person chooses a favourite and then "Remove"
- **THEN** it is not in the list any more, and the folder stays

#### Scenario: Favourites in the list of places
- **WHEN** the person opens the list of places
- **THEN** the favourites are in it, and open in the same way

#### Scenario: Settings without favourites
- **WHEN** the settings file is from a version without favourites
- **THEN** all settings are used, and the list is empty

#### Scenario: A favourite written by hand
- **WHEN** an entry in the settings file has no path
- **THEN** only this one is not shown, and it stays in the file

### Requirement: Missing folders

Ferro SHALL say clearly if a favourite cannot be opened, and keep it in the list.

#### Scenario: The folder is gone
- **WHEN** the person opens a favourite whose folder does not exist any more
- **THEN** the reason is shown, the list stays open, and the panel stays where it is

#### Scenario: The connection is not saved
- **WHEN** the person opens a favourite on a server that is neither saved nor open
- **THEN** the reason is shown, and the panel stays where it is

### Requirement: Favourites on servers

A favourite on a server SHALL use the open connection, or connect first. Its folder MUST NOT be used for anything else.

#### Scenario: A favourite on an open server
- **WHEN** the person opens a favourite on a server that is connected
- **THEN** the folder opens without connecting again

#### Scenario: A favourite on a closed server
- **WHEN** the person opens a favourite on a saved server that is not connected
- **THEN** Ferro connects, and then opens the folder of the favourite

#### Scenario: Connecting to a favourite is cancelled
- **WHEN** connecting fails or is cancelled, and the person opens the same server normally later
- **THEN** the server opens with its first folder
