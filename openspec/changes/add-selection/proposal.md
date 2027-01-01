# Add selection by pattern, filter, comparing and jumping to a name

Status: **accepted**. The owner asked for it.

## Why

In a folder with many files, selecting one by one takes long, and the files that differ between two folders are hard to find.

## What Changes

- **+** and **-** select and unselect by a pattern, and **\*** inverts the selection.
- A filter in the menus Left and Right shows only the files that fit a pattern.
- **Compare folders** selects in both panels what is missing or differs on the other side.
- **Ctrl+S** and then letters move the cursor to a name.

## Capabilities

### New Capabilities

- `item-selection`: selecting by pattern, inverting, filtering and comparing.
- `name-jump`: finding a name in the panel while typing.

### Modified Capabilities

None.

## Out of scope

- Regular expressions, and patterns for sizes and times.
- Comparing what is inside of subfolders.
- Changing files after a comparison. F5 copies what is selected.

## Impact

No new dependency. `View` also says whether the person selected something.
