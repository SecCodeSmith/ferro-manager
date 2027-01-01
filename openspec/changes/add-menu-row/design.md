# Design

## Decisions

### 1. F9 opens a menu at once

F9 opens the menu of the active panel with its first entry selected. The first letter after F9 chooses a menu, even if the open menu has an entry with the same letter. After that, letters choose entries. So `F9 L H` works as in Midnight Commander.

### 2. Letters light up only after F9

Without F9 the row stays calm.

### 3. A resting mouse does nothing

If the pointer lies where a menu opens, the first entry stays selected until the mouse is really moved.

## Open Questions

1. Should viewing (F3) and editing (F4) come next? Recommendation: **yes**, F3 first, as its own change. **Done** in `add-everyday-functions`.
