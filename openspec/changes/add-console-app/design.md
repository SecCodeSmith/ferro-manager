# Design

## Decisions

### 1. One crate for what both apps share

`ferro-common` holds menus, settings and the wording of the questions. A new menu entry or question appears in both apps, and the compiler shows where one is missing.

### 2. No own terminal

For a command the app leaves its screen, gives the terminal to the command and takes it back afterwards. It waits for a key only if there was output or an error. Ctrl+O shows the last output again.

### 3. A closed terminal is noticed

The library for the keys reads a closed terminal forever and uses a whole processor. So Ferro asks the system first whether the terminal is still there. If it is gone, running jobs are cancelled and cleaned up, and the app ends after at most ten seconds. What is left is found at the next start, like after a crash.

### 4. Keys that a terminal cannot send

Not every terminal sends every key. Everything can be reached with F9 and letters.

### 5. The look of Midnight Commander, modernised

The owner chose it as the model. Ferro takes over the order of the screen and the blue and green surfaces, and no code or colour files, because those are under the GPL. The colours are darker for more contrast. **Dark** in the settings makes the panels almost black. Terminals with 256 colours get their own blue.

F2, F3, F4 and F7 stay without a name until their functions exist.

## Dependencies

- `ratatui` and `crossterm`: draw the screen and read the keys.
- `signal-hook`: closes in order when the terminal goes away.
- `jiff`: local times in `ferro-common`, instead of GTK's library.
- `shlex`: quotes names in `ferro-common`, instead of GTK's library.
- `rustix` (`event`, `process`): gives the terminal to a command and sees when it is closed.

## Open Questions

1. Should F10 ask before it exits? Recommendation: **no**, as in the settings now. A running job always asks.
2. Which name should the program have? Recommendation: **keep `ferro-console`**, and `ferro` for the desktop app.
