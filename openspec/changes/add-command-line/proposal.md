# Add the command line

Status: **waiting for review**. The owner asked for a field for `cd` and other commands. This text and a first version were made together.

## Why

Typing `cd /etc` or a short command is often faster than looking for a folder or opening a terminal.

## What Changes

- A line below the panels. Typing in a panel writes there.
- `cd` moves the active panel, also on a server.
- Other commands run with the person's shell in the folder of the active panel. Their output appears below the panels.

## Capabilities

### New Capabilities

- `command-line`: the line and the output in the window.
- `command-running`: what a line means, running and stopping.

### Modified Capabilities

None.

## Out of scope

- Programs that need a terminal or input, such as `vim`, `top` or `sudo` with a password.
- Commands on a server.
- Completing names with Tab.

## Impact

- Ferro cannot undo what a command does. It is not in the history of jobs.
- `ferro-desktop` uses `rustix`, which the other crates already need.
