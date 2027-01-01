# Add favourites and name completion

Status: **accepted**. The owner asked for it.

## Why

People use the same few folders every day, and long names are slow to type.

## What Changes

- Ctrl+B shows the favourite folders. One can be opened, added or removed there. Places lists them too.
- A favourite can be on a server. Ferro connects first if it has to.
- Tab completes the word in the command line: programs, files and folders.

## Capabilities

### New Capabilities

- `favourites`: folders that a person wants to find again.
- `name-completion`: what Tab does in the command line.

### Modified Capabilities

None. With an empty command line Tab still goes to the other panel.

## Out of scope

- Own keys for single favourites, and another order of the list.
- Completing options, variables and the names of other users.
- Completing folders on a server that the panel does not show.

## Impact

No new dependency. `settings.toml` gets a list of favourites. Older versions ignore it, and drop it when they save.
