# Spec Delta

## Purpose

Defines the files that a release offers.

## ADDED Requirements

### Requirement: Packages for common systems

A release SHALL have `.deb`, `.rpm` and `.tar.xz` files, with both apps, with only the app for the desktop and with only the app for the terminal.

#### Scenario: Install both apps
- **WHEN** a person installs the package `ferro` on a fresh system
- **THEN** both apps start, and the desktop app is in the menu

#### Scenario: Short commands
- **WHEN** a person types `fe` or `fe-ui` in a terminal on Linux
- **THEN** the app for the terminal or the one for the desktop starts

#### Scenario: Computer without a desktop
- **WHEN** a person installs the package `ferro-console`
- **THEN** the app for the terminal starts, and GTK is not needed

#### Scenario: Only the app for the desktop
- **WHEN** a person installs the package `ferro-ui`, also next to `ferro-console`
- **THEN** the desktop app starts and is in the menu

#### Scenario: Change to both apps
- **WHEN** a person installs `ferro` while `ferro-ui` or `ferro-console` is installed
- **THEN** it takes their place without an error

#### Scenario: Remove
- **WHEN** a person removes the package
- **THEN** both apps are gone

### Requirement: Libraries of the system

On Linux, the apps SHALL use OpenSSL, zlib, SQLite, libssh2 and GTK of the system, so that the system repairs them.

#### Scenario: Needed libraries
- **WHEN** a person installs a package on Linux
- **THEN** the system installs the libraries that are missing

### Requirement: Small downloads

For Linux, every file with only one of the apps SHALL be smaller than 1,000,000 bytes.

#### Scenario: Limit
- **WHEN** a package with only one app reaches the limit
- **THEN** no release is made
