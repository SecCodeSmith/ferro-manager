# Design

## Decisions

### 1. Both are jobs

Renaming and creating a folder go through the journal like a copy. So undo, the history and the recovery after a crash work without special cases in the apps. The rename uses the same exclusive call as a move, so it can never replace an item.

### 2. Undo of a new folder removes only an empty one

It is removed directly and not put into the trash, because there is nothing in it to lose. With anything inside, the folder stays.

### 3. Recovery accepts an empty folder

If Ferro dies right after creating the folder, the journal does not know its number yet. An empty folder with this name then counts as the one of the job. If it came from another program, an undo removes at most an empty folder.

### 4. View and edit use what is there

In a terminal people have `less` and their editor already. The desktop app shows at most 1 MB in its own window, because GTK becomes slow with more, and very long lines are broken for the same reason. Edit there starts the program that the desktop uses for texts.

## Risks

- On exFAT and FAT, `photo.JPG` and `photo.jpg` are the same name. Changing only capital letters is refused there as "in use". Renaming twice works.
