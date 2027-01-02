# Copy many small files faster

Status: **accepted**. The owner asked for it.

## Why

A job waited for the disk about five times for every file. So 5,000 small files took ten times as long as in Midnight Commander.

## What Changes

- Small files of a copy are copied in groups. Each step is done for the whole group, and the disk is flushed once for all of them where that is possible.
- The safety of a copy stays the same: complete before it gets its name, nothing replaced without a decision, recovery after a kill at any point.
- A skipped file cannot count as copied any more when the job dies right after the answer.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `file-transfer`: many small files.

## Out of scope

- Moves to another disk, overwritten files and copies with the checksum check. They still go file by file.
- Copies from and to servers.

## Impact

No new dependency and no change of the journal's format.
