# Design

## Context

`ferro-core` is a plain Rust library for Linux. Both future interfaces use it, so it has no interface code and prints nothing.

## Goals

- No lost file at any interruption point.
- Small: few dependencies, no async runtime.
- Every scenario can be tested without a screen.

## Decisions

### 1. Copy: temporary file, flush, exclusive rename

1. Create `.ferro-<job>-<item>.part` in the target folder, with exclusive create and mode `0600`.
2. Copy in chunks with `copy_file_range`, falling back to read and write. Check pause and cancel between chunks.
3. Set the kept details, flush the file, and compare the source with its state before the copy.
4. Rename to the final name with `renameat2(RENAME_NOREPLACE)`, then flush the folder.

`std::fs::rename` is not used, because it replaces an existing file silently. `std::fs::copy` is not used, because it has no progress or cancel.

Some file systems do not support the exclusive rename. There the fallback is `linkat`, which also fails if the name exists, then removing the temporary name. Folders use an own empty folder instead, because a plain rename can replace only an empty folder.

If hard links are missing too, the job asks first. Then it takes the final name with an empty file and renames the complete temporary file over it. This is better than writing under the final name, as first planned: a half-written file is never visible, only an empty one for a moment. What remains is a tiny gap in which another program could write into the empty file.

### 2. Overwrite: old item to trash, then exclusive rename

For a moment the name does not exist. The journal records both steps, so recovery either finishes the rename or puts the old item back.

### 3. Folder access through open folder handles

Steps use folder handles and `openat`-style calls with `O_NOFOLLOW`, not full paths. If another program swaps a folder for a symbolic link, the job cannot be led outside the planned folders.

### 4. Journal: SQLite

SQLite in WAL mode with `synchronous=FULL`, at `$XDG_STATE_HOME/ferro/journal.db`, mode `0600`. The alternative was our own append-only file: smaller, but we would have to write and test crash-safe storage and locking ourselves.

Each running job holds a file lock. The kernel releases it when the process dies, so recovery can tell a crashed job from a running one.

### 5. Threads and channels

Each job runs on worker threads. Progress goes through a slot that keeps only the newest value, so a slow reader cannot fill memory. Questions and results use a channel that never drops messages.

### 6. Trash is written in this crate

The library needs the exact trash location for undo and recovery. The rules come from the freedesktop.org Trash specification: home trash, then `.Trash/<uid>` if it passes the safety checks, then `.Trash-<uid>`. The information file is created exclusively before the item is moved.

### 7. Paths

Paths stay as `OsStr` bytes everywhere, including the journal, where they are stored as blobs.

## Crates

| Crate | Purpose |
| --- | --- |
| `rustix` | Safe access to Linux system calls |
| `rusqlite` (with SQLite inside only on Windows) | Journal |
| `thiserror` | Error types |
| `tempfile` | Tests only |

`ferro-core` has `#![forbid(unsafe_code)]`.

Step results are written together with the next intended step. If the process dies in between, recovery reads the truth from the file system. This halves the number of flushes.

The checksum check compares both files byte by byte, which is stricter and needs no hash crate.

## Measured

Release build on a virtual machine with a fast disk, ext4, 2026-12-31. `cargo run --release -p ferro-core --example measure`.

| Case | Time |
| --- | --- |
| 10,000 files of 4 KB, planning | 0.04 s |
| 10,000 files of 4 KB, copying | 7.7 s |
| One file of 4 GB, copying | 2.8 s |

The small files are faster since the change `speed-up-small-files`. A USB stick or a hard disk will be much slower with small files. The 10 GB file was not measured.

## Testing

- Each scenario has a test that quotes its name in a comment.
- **Kill test:** a child process runs a random job and is killed with `SIGKILL` at a random moment; recovery runs, and every original file is checked by checksum. 1,000 runs before release, 100 in CI.
- **Fault points:** named stops before and after every step, so each step is also hit on purpose and not only by chance.
- **Full disk:** a small `tmpfs`.
- **File systems:** ext4, Btrfs, XFS and exFAT images in CI.

`SIGKILL` does not simulate a power cut, because data already given to the kernel survives. Flushing protects against power loss, but this change does not prove it by test.

## Risks

- **Flushing each file makes many small files slow.** Solved by the change `speed-up-small-files`, which flushes in groups.
- **Network folders mounted by Linux** can behave differently. NFS and SMB mounts are not promised in this change.

## Open Questions

The owner has not answered these yet. The code follows the recommendations.

1. On file systems with neither exclusive rename nor hard links, should Ferro **(a)** refuse and explain, or **(b)** write directly under the final name after a warning? Recommendation: **(b)**, with the warning, because USB sticks must work.
2. Should checksum checking be on by default for moves between file systems? Recommendation: **on**. It reads the data twice and is slower, but the source is deleted afterwards.
