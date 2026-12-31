# Add the console app

Status: **waiting for review**. The owner asked for a console version. This text and a first version were made together.

## Why

On a server or in a terminal there is no window. The same two panels, keys and safe file jobs should work there too.

## What Changes

- A second app, `ferro-console`, for the terminal. It looks like Midnight Commander in calmer colours and works like the desktop app: the row of menus, both panels, questions, history, servers, SSH keys, settings and the command line.
- Commands run in the real terminal, so `vim`, `top` and `sudo` work.
- What both apps need moves to a new crate, `ferro-common`: menus, settings, wording of the questions, reading of folders.

## Capabilities

### New Capabilities

- `console-app`: file work with the keyboard in a terminal.
- `console-terminal`: what the app does with the terminal, for commands and at the end.

### Modified Capabilities

None.

## Out of scope

- What Midnight Commander has and Ferro does not, such as a viewer, an editor, search and archives. Each gets its own change after the owner chooses it.
- Commands on a server.
- Windows and macOS.

## Impact

- The console app needs neither GTK nor a desktop.
- Both apps share the settings, the saved servers and the history.
