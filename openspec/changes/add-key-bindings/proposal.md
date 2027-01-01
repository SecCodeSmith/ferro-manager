# Add key bindings

Status: **waiting for review**. The owner asked for own keys. This text and a first version were made together.

## Why

People come from other file managers with other keys, and some terminals and desktops keep keys for themselves.

## What Changes

- The menu Settings has the entry **Change keys**. It lists every command and takes a new key by pressing it.
- Changed keys are kept in `settings.toml`, and both apps use them.
- Menus, the list of all keys and the row at the bottom show the keys that are in use.

## Capabilities

### New Capabilities

- `key-bindings`: which key does what, and how a person changes it.

### Modified Capabilities

None. The default keys stay the same.

## Out of scope

- Other letters in the menus.
- Sequences of keys, and keys for commands of the person.
- Keys for moving, selecting and writing.

## Impact

No new dependency.
