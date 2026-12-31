# Add file operations

Status: **built, waiting for review**. The owner asked to start the work on 2026-12-31 without answering the open questions in `design.md`, so the recommendations were used.

## Why

Every other part of Ferro depends on copying, moving and deleting files without losing data. This is the riskiest code in the project, so it is specified and tested first, without any user interface.

## What Changes

- Add a library, `ferro-core`, that runs file jobs on local Linux file systems.
- Copy and move files and folders, with conflicts decided by the caller and never by accident.
- Delete by moving to the desktop trash. Permanent delete is a separate operation.
- Run jobs in the background with progress, pause and cancel.
- Record every step in a journal, so a job can be undone and an interrupted job can be recovered.

## Capabilities

### New Capabilities

- `file-transfer`: copying and moving files and folders, conflicts, and which file details are kept.
- `file-deletion`: moving to trash, restoring, and permanent delete.
- `job-control`: planning, progress, pause, cancel, and errors inside a job.
- `job-journal`: recording steps, recovery after a crash, and undo.

### Modified Capabilities

None. This is the first change.

## Out of scope

- Any user interface, sorting, filtering and search.
- Remote servers, archives and the password vault.
- Windows and macOS.
- Hard links between copied files: each becomes a separate file, and the job reports it.

## Impact

- New crate `crates/ferro-core`. Linux only.
- New dependencies, all compatible with the MIT licence: `rustix`, `rusqlite` with bundled SQLite, `thiserror`; `tempfile` for tests.
- One new file for each user: the journal, in the XDG state folder.
