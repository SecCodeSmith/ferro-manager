# Design

## Context

The library already decides what is safe. The interface shows its state, asks its questions and never touches a file itself.

## Goals

- The window never freezes: every call that reads a disk or the journal runs on another thread.
- Everything can be done with the keyboard.
- It is always clear which panel is the source and which is the target.

## Decisions

### 1. Plain GTK 4 without libadwaita

Ferro should look the same on every desktop and stay light. The style is one CSS file with a light and a dark set of colours. The owner chose the order of the window: between Total Commander and Midnight Commander. From the first come the buttons for disks and servers above each panel, the free space beside them and the status line. From the second come the menu bar, the row `..`, the strong bar for the cursor and the keys at the bottom. By day the tables are white, by night blue. Neither pictures nor code are taken from them.

### 2. Questions appear inside the window

A question covers the window and the panels cannot be used until it is answered, so an answer always belongs to the visible question. Questions of several jobs wait in a queue. Escape always means the answer that changes nothing.

### 3. No question before copy, move and trash

These jobs can be undone, so they start at once. The interface asks first only if the plan found a problem, or for a permanent delete.

### 4. Polling

The interface reads the newest progress ten times a second. The library keeps only the newest value, so nothing piles up.

## Crates

| Crate | Purpose |
| --- | --- |
| `gtk4` | The interface. It brings GLib, GIO and Pango |

## Risks

- **Very large folders:** GTK creates widgets only for visible rows, but reading and sorting 100,000 entries was not measured yet.

## Open Questions

1. Should Ferro ask before every copy and move, as many two-panel managers do? Recommendation: **no**, because undo is safer than a question that people stop reading.
2. Should creating folders and renaming become jobs in `ferro-core`, with journal and undo? Recommendation: **yes**, as the next change, because a file manager is not complete without them.
