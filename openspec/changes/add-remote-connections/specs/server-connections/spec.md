# Spec Delta

## Purpose

Defines how Ferro saves connections, checks that a server is the right one, and logs in.

## ADDED Requirements

### Requirement: An address is enough

Ferro SHALL open a server from an address like `user@host:port/folder`, where only the host is needed. It MUST NOT save the address unless the person wants it.

#### Scenario: Short and long addresses
- **WHEN** an address is typed
- **THEN** missing parts have their usual values, and a wrong address is refused before anything is sent

### Requirement: Saved connections contain no secrets

Ferro SHALL save name, address, user, first folder and the way to log in. The file MUST be readable by its owner only and MUST NOT contain a password or passphrase.

#### Scenario: Save a connection
- **WHEN** a connection is saved, changed and removed
- **THEN** the list is right after each step, and the file has mode 0600

#### Scenario: Settings file is damaged
- **WHEN** the settings file cannot be understood and a connection is saved
- **THEN** an error is reported and the file is unchanged

#### Scenario: Unusable values
- **WHEN** the host, port, user, name or folder cannot be used
- **THEN** nothing is saved and the reason is given

### Requirement: The host key is checked before login

Ferro MUST NOT send a password or use a key before the host key is trusted. It SHALL use the user's `known_hosts`, including hashed names and patterns.

#### Scenario: New server
- **WHEN** no key is known for the server
- **THEN** login is refused until the key is accepted, and then it is written to `known_hosts`

#### Scenario: Changed host key
- **WHEN** another key is known for the server
- **THEN** the key cannot be accepted, login is refused and `known_hosts` is unchanged

#### Scenario: Revoked host key
- **WHEN** the key is marked as revoked
- **THEN** it cannot be accepted

#### Scenario: Server with several host keys
- **WHEN** only one of the server's keys is known
- **THEN** this one is used and the server is trusted

#### Scenario: Hashed name
- **WHEN** `known_hosts` contains the server with a hashed name
- **THEN** the server is trusted

### Requirement: Login with key, agent or password

Ferro SHALL log in with one key file, with the SSH agent, or with a password.

#### Scenario: Protected key
- **WHEN** the key has a passphrase
- **THEN** a wrong passphrase is reported, and the right one logs in without a new connection

#### Scenario: SSH agent
- **WHEN** the agent has an accepted key
- **THEN** the login works without a question

#### Scenario: Wrong password
- **WHEN** the server does not accept the password
- **THEN** an error is reported and nothing is opened

### Requirement: Server names stay names

A name from a server MUST NOT lead outside of its folder.

#### Scenario: Server sends a path as a name
- **WHEN** a folder on the server contains names such as `../x` or `/etc/passwd`
- **THEN** these entries are left out
