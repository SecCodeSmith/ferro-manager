# Add the row of menus

Status: **waiting for review**. The owner asked for a row of menus like in Midnight Commander, with one clear word for each menu, and requires that Ferro can be used with the keyboard alone. This text and a first version were made together.

## Why

People who know Midnight Commander reach everything with F9 and two letters.

## What Changes

- A row with six menus below the title: **Left**, **Actions**, **Panels**, **Connections**, **Settings** and **Right**. Each is one word in a green bar, with the key F9 at the end.
- Everything that needed the mouse gets a key or an entry.

## Capabilities

### New Capabilities

- `menu-row`: the menus and their letters.
- `keyboard-use`: no function needs a mouse.

### Modified Capabilities

None.

## Out of scope

- Own keys.
- Viewing and editing files, filters, and FTP.

## Impact

- `ferro-desktop` only. No new dependency.
