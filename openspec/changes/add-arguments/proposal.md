# Add arguments

Status: **first version made**. The owner asked for arguments with a help text.

## Why

Both apps took two folders and told nothing about it. A wrong option or folder was ignored or ended without a reason.

## What Changes

- `--help` explains every argument, with examples.
- `--connect` opens a server.
- `--notes`, `--licence` and `--version` print what the window about Ferro shows.
- A wrong option is named.

## Capabilities

### New Capabilities

- `start-arguments`: what a person can write after the name of the program.

### Modified Capabilities

None.

## Out of scope

- Passwords as an argument. Other people on the computer could read them.
- File jobs without a window, such as a copy.

## Impact

- Both apps use the same code in `ferro-common`. There is no new dependency.
