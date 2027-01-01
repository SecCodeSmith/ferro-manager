# Spec Delta

## Purpose

Defines the files that a release offers.

## ADDED Requirements

### Requirement: Packages for common systems

A release SHALL have `.deb`, `.rpm` and `.tar.xz` files, with both apps and with only the app for the terminal.

#### Scenario: Install both apps
- **WHEN** a person installs the package `ferro` on a fresh system
- **THEN** both apps start, and the desktop app is in the menu

#### Scenario: Computer without a desktop
- **WHEN** a person installs the package `ferro-console`
- **THEN** the app for the terminal starts, and GTK is not needed

#### Scenario: Change to both apps
- **WHEN** a person installs `ferro` while `ferro-console` is installed
- **THEN** it takes its place without an error

#### Scenario: Remove
- **WHEN** a person removes the package
- **THEN** both apps are gone

### Requirement: Small app for the terminal

For Linux, every file with only the app for the terminal SHALL be smaller than 1,000,000 bytes.

#### Scenario: Limit
- **WHEN** a package with only this app reaches the limit
- **THEN** no release is made
