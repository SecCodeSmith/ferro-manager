# Spec Delta

## Purpose

Defines how Ferro manages the SSH keys in `~/.ssh`. OpenSSH can use them too.

## ADDED Requirements

### Requirement: Keys are listed with their protection

Ferro SHALL list the key pairs in `~/.ssh` with kind, fingerprint and comment. It MUST show whether a passphrase protects them and whether other users can read them.

#### Scenario: List keys
- **WHEN** the folder contains keys and other files
- **THEN** only the keys are listed, and a key that others can read is marked

### Requirement: Create and import keys

Ferro SHALL create Ed25519 keys and import existing OpenSSH keys. Private files MUST have mode 0600 from the first moment. An existing file MUST NOT be replaced.

#### Scenario: Create a key
- **WHEN** a key with a passphrase is created
- **THEN** `ssh-keygen` can open it with this passphrase only

#### Scenario: Key name is in use
- **WHEN** a file with the name exists, private or public
- **THEN** nothing is written

#### Scenario: Import a key
- **WHEN** a key file is imported
- **THEN** a pair with mode 0600 is created and the original is unchanged

### Requirement: Change the passphrase

Ferro SHALL set, change and remove the passphrase of a key. A crash MUST leave either the old or the new file.

#### Scenario: Change a passphrase
- **WHEN** the old passphrase is wrong
- **THEN** the file is unchanged, and with the right one only the new passphrase works

### Requirement: Allow a key on a server

Ferro SHALL add a public key to `authorized_keys` of an open connection. Other lines MUST NOT change.

#### Scenario: Allow a key
- **WHEN** a key is allowed twice
- **THEN** it is there once, and earlier lines are unchanged even without a line break at the end
