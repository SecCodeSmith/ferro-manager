# Design

## Decisions

### 1. The item with the cursor is not a selected one

Jobs use the item with the cursor when nothing is selected. Selecting by pattern must not add that item, so a `View` says whether its items were really selected.

### 2. Inverting leaves folders alone at first

A folder can hold very much, and inverting is mostly used for files. So folders take part only if at least one of them is selected already: then the person is working with folders.

### 3. The filter hides at once

The folder is read again after a new filter. Files that it hides are unselected before that, so that a quick key cannot start a job with them. Folders are always shown, because they are the way to other files.

### 4. Comparing reads both folders again

The shown rows can be old or still on their way, and then everything would look missing. So both folders are read again on another thread, and a folder that cannot be read ends the comparison. Files that the filter of one of the panels hides are left out on both sides.

### 5. The newer file is selected

With another time only the newer file is selected, so F5 in that panel brings the other folder up to date. File systems and servers store times differently, so 2 seconds do not count. With the same time and another size nobody knows which one is right, so both are selected. This is also so for the content.

### 6. Links are not followed

A link equals only a link with the same target. So nothing outside of the two folders is read. Pipes and devices are never opened, because that could block for ever.

### 7. Jumping finds the start of a name first

All names that start with the text come before the ones that contain it. The search is one function for both apps, and each app only moves its cursor.

### 8. A space belongs to the text of a jump

Many names have spaces. So Space writes one and does not select while the jump is on.
