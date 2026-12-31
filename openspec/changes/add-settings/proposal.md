# Add settings

Status: **waiting for review**. The owner asked for settings in the menu like in Midnight Commander. This text and a first version were made together.

## Why

People work differently. Some want a question before every copy, others want none.

## What Changes

- The menu Settings has the entries **Copying and start**, **Layout**, **File list**, **Confirmation** and **Colours**.
- The settings are kept in `~/.config/ferro/settings.toml`.

## Capabilities

### New Capabilities

- `settings`: how settings are kept.
- `settings-windows`: what can be chosen, and the windows for it.

### Modified Capabilities

None. The default values keep the behaviour that Ferro had before.

## Out of scope

- Turning off the question before a permanent delete.
- Replacing files without a question.
- Own keys, colour themes and other columns.

## Impact

- `ferro-desktop` uses `serde` and `toml`, which `ferro-remote` already needs.
