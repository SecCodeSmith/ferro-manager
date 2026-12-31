# Spec Delta

## Purpose

Defines the row of menus at the top of the window.

## ADDED Requirements

### Requirement: Two letters after F9

F9 SHALL open a menu with its first entry selected and mark the letters of all menus. One letter MUST choose the menu and the next one the entry.

#### Scenario: SSH in the left panel
- **WHEN** F9, L and H are pressed
- **THEN** Ferro asks for an address and opens it in the left panel

#### Scenario: A saved server
- **WHEN** F9, R and 1 are pressed
- **THEN** the first saved connection opens in the right panel

#### Scenario: Every letter is clear
- **WHEN** a menu is open
- **THEN** every entry has a letter that no other entry of this menu has

#### Scenario: Arrow keys
- **WHEN** a menu is open and Left or Right is pressed
- **THEN** the next menu opens

#### Scenario: Escape
- **WHEN** a menu is open and Escape is pressed
- **THEN** it closes and the panel has the focus again

### Requirement: One clear word

The name of each menu SHALL be one word that tells what is inside, in a coloured bar that stands out from the panels. The bar SHALL also show the key F9.

#### Scenario: Looking for SSH keys
- **WHEN** a person looks for SSH keys in the row
- **THEN** the menu "Connections" has them
