# Add desktop app

Status: **waiting for review**. A first version was built together with this text, because the owner asked to see the interface. The owner has not accepted these requirements yet.

## Why

`ferro-core` can copy, move and delete safely, but only a program can use it. People need a window with two folders side by side, where every job, question and error of the library is visible.

## What Changes

- Add a program, `ferro`, in a new crate `ferro-desktop`, written with GTK 4.
- Show two folder panels. The active one is the source, the other one is the target.
- Start copy, move, trash and permanent delete from the keyboard or with buttons.
- Show running jobs with progress, pause and cancel, and ask the library's questions.
- Show the history with undo, and offer to continue interrupted jobs at the next start.

## Capabilities

### New Capabilities

- `file-browsing`: the two panels, moving through folders, sorting and selecting.
- `job-interface`: starting jobs, progress, questions, results, history and recovery.

### Modified Capabilities

None.

## Out of scope

- Creating folders and renaming. `ferro-core` has no such jobs yet, and the interface must not change files without the library.
- Searching, filtering, tabs, bookmarks, previews and drag and drop.
- A view of the trash. Undo covers a wrong delete until then.
- The terminal app, translations and packages for distributions.

## Impact

- New crate `crates/ferro-desktop`. `ferro-core` does not change.
- New dependency: `gtk4`, MIT licence, which uses the system's GTK 4.12 or newer.
- CI needs the package `libgtk-4-dev`.
