# Spec Delta

## Purpose

Defines how a person gives several items new names at once.

## ADDED Requirements

### Requirement: New names by a pattern

F2 with several selected items SHALL ask for a pattern. In it `*` is the old name without its ending, and `#` is the number of the item in the order of the panel, starting with 1, with at least as many digits as there are `#`. The old ending SHALL stay, unless the pattern has a dot after its last `*` or `#`. A folder has no ending.

#### Scenario: Numbered names
- **WHEN** the pattern is `Holiday ##` for `b.jpg` and `c.tar.gz`
- **THEN** the new names are `Holiday 01.jpg` and `Holiday 02.tar.gz`

#### Scenario: Another ending for all
- **WHEN** the pattern is `*.jpeg` for `a.jpg`
- **THEN** the new name is `a.jpeg`

#### Scenario: Replace a text in the names
- **WHEN** the person writes a text in "Replace" and another one in "With"
- **THEN** every such text in the old names is replaced before the pattern is used, and the endings stay

### Requirement: Look before the change

Ferro SHALL show the old and the new names before it changes anything, and start only after the person confirms. Items that keep their name SHALL be left out.

#### Scenario: Names are shown first
- **WHEN** the person gives a pattern that can be used
- **THEN** Ferro lists each old name with its new name, and the person can go back with everything that was written

#### Scenario: No name changes
- **WHEN** every item would keep its name
- **THEN** nothing is started, and Ferro says so

#### Scenario: Mistakes in the new names
- **WHEN** two items would get the same name, a name is not possible, or another item of the folder has it
- **THEN** nothing changes, and the form stays with the reason

#### Scenario: Another item is not shown
- **WHEN** a hidden item, or one that the filter leaves out, has one of the new names
- **THEN** the form comes again with the reason and with what was written

### Requirement: One job that can be undone

On this computer the new names SHALL be given by one job in the journal. Undo SHALL give all old names back. The job MUST NOT replace any item, whatever the settings say about names in use.

#### Scenario: Undo several new names
- **WHEN** the person undoes the job once
- **THEN** all items have their old names again

#### Scenario: Killed while renaming several items
- **WHEN** the process dies at any point of the job or of its undo
- **THEN** every item has its old or its new name, and the job can be continued to its end

#### Scenario: A new name is taken meanwhile
- **WHEN** another program uses one of the new names before its item is renamed
- **THEN** this item keeps its old name and is reported, the other items are renamed, and nothing is replaced

#### Scenario: Names with the keyboard for several items
- **WHEN** the person selects items, presses F2, writes a pattern and confirms twice
- **THEN** the items have their new names and are still selected, and Ctrl+Z gives the old names back

### Requirement: Names that depend on each other

Ferro SHALL rename an item before another one takes its name. It MUST refuse names that go around in a circle, and say why.

#### Scenario: A chain of names
- **WHEN** `1` becomes `2`, and `2` becomes `3`
- **THEN** both items have their new names, and undo works

#### Scenario: Two items swap their names
- **WHEN** `1` becomes `2`, and `2` becomes `1`
- **THEN** nothing changes, and Ferro says that other names are needed first

### Requirement: Several names on a server

On a server Ferro SHALL rename the items one after the other, and the person can stop it. It MUST NOT replace another item there. The preview SHALL say that it cannot be undone.

#### Scenario: Rename several items on a server
- **WHEN** the person confirms the new names on a server
- **THEN** the items are renamed there, and Ferro says how many

#### Scenario: Some names fail on a server
- **WHEN** some items cannot be renamed, or the person stops the work
- **THEN** the others keep their new names, and Ferro says how many were renamed and the first reason
