# Design

## Decisions

### 1. One walk for both functions

`tools/tree.rs` reads one folder after another, here or on a server. It knows nothing about names or sizes. Folders near the start come first, because they are what people usually mean, also if a search is stopped or finds too much. A link is an item of its own and is never entered, so a walk always ends.

### 2. Only one thread

Measured on `/usr` with 110,000 items and 6.8 GB, in memory already, with a small test program: all names take 0.07 s, all sizes 0.08 s more, and a text 1.9 s. Four threads would only help the last one, and a real disk is the limit there.

### 3. Files that are not text are not read

A file with a zero byte in the first block that is read, at most 64 KB, is not a text. F3 has a similar rule for what it can show. Without this rule a search reads every film and picture to its end: `/usr` takes five times as long, and a server would have to send all of it. The form says it.

### 4. The system's own folders are found by their type

On Linux `/proc` and `/sys` look like folders but are not on a disk. One of their files claims to have 128 TB. `/proc/mounts` lists them with the types `proc` and `sysfs`. It is read once for each walk, so nothing is asked for each folder. They are left out, except if the walk starts in them. Other disks below the start are not left out, because `/home` is often one. If the start is reached through a link, these folders are not noticed.

### 5. Hidden items

The check in the form starts like the panel. If a found item is hidden and the panel does not show such items, **Go to** says so and offers its folder. Changing a setting of the person without a question would be worse.

### 6. A size is the sum of the lengths of the files

The panel shows the same number for files. A file with several names on Linux counts once in each folder and once in the total. Servers and Windows do not tell Ferro about such files cheaply, so there each name counts.

### 7. Sizes stay until another folder is opened

Counting again after every change would make the panel slow. A folder that was not counted sorts like an empty one.

## Open Questions

None.
