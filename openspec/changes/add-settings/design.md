# Design

## Decisions

### 1. Only harmless answers can be the default

If a name is in use, Ferro can always skip or keep both. "Always replace" is not offered, because one forgotten setting could then cost many files.

### 2. No setting removes protection

The library checks moves between disks even if comparing is off. The question before a permanent delete has no switch.

### 3. Settings work at once

There is no "Save setup" as in Midnight Commander. A change is used and saved in one step.

## Open Questions

1. Should Ferro ask before copy, move and trash by default? Recommendation: **no**, because undo is safer. People who are used to Midnight Commander can turn it on.
