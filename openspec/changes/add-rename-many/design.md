# Design

## Decisions

### 1. Two signs and a replacement

`*` is the old name without its ending, and a row of `#` is a number with at least as many digits. This is enough for most sets of files, fits in one line of help, and needs no regular expressions. The text in "Replace" is changed first, and only before the ending: otherwise replacing `x` would also change every `.txt`. What the old name or the replacement contains is never read as a sign, so a `#` in an old name stays. The signs themselves cannot be written with the pattern, only with "With".

An ending starts at the last dot, or at `.tar` before it, like in the names that Ferro makes for "keep both". A folder has no ending, a dot at the start does not begin one, and an ending has no space.

The old ending stays unless the pattern has a dot after its last sign. So `Holiday ##` keeps `.jpg`, `*.jpeg` changes it, and `v1.2 *` keeps it.

### 2. One check for both places

`ferro_core::order_renames` checks the names of one folder without looking at the disk: possible names, two equal names, names of other items, and circles. It returns the order of the work. The form uses it with the items of the panel, so that it can say at once what is wrong. The engine uses it again and also looks at the disk. A server gets the same order.

The panel does not show all items if it has a filter or leaves out hidden files. Only then the folder is read once more, as work in the background, before the preview.

### 3. Chains are ordered, circles are refused

With `a → b` and `b → c`, `b` is renamed first. A circle such as `a → b` and `b → a` would need a third name for a moment. A crash or another program could then leave an item with a name that the person has never seen. So Ferro refuses it and says why. Two renames with other names in between lead to the same result.

### 4. Nothing is replaced, also if the settings say so

The answer for names in use in the settings is for copies. In a chain, "overwrite" would put an item of the same job into the trash after an earlier step failed. So a name that is taken after the plan was made is a failure of this one item, and the job goes on without a question.

### 5. The journal needs nothing new

The job has the kind "rename" and one rename step for each item, which the journal, the recovery and the undo know already. The items are stored in the order of the work, and undo goes backwards, so chains are safe there too. The job has no target, because there is no single new path.

### 6. A single changed name is a usual rename

If only one of the items gets another name, the job is the same as with F2 for one item.

## Risks

- On exFAT and FAT, `photo.JPG` and `photo.jpg` are the same name. As for one item, changing only capital letters is refused there on Linux.
- Every step is stored before it happens, as for a move. Thousands of items take some seconds.
