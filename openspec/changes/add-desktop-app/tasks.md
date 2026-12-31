# Tasks

## 0. Approval

- [ ] 0.1 The owner reviews the first version, answers the open questions and accepts this change. Check: the answers are written into `design.md`.

## 1. First version

- [x] 1.1 Two panels with sorting, hidden files and folder changes. Check: seen in the running app.
- [x] 1.2 Copy, move, trash and permanent delete with progress, questions and results. Check: seen in the running app.
- [x] 1.3 History, undo and recovery. Check: the app was killed during a copy of 6,000 files and continued it.

## 2. Before it is finished

- [ ] 2.1 Automatic interface tests for every scenario. Check: `scripts/check-scenarios.sh` covers this change too.
- [ ] 2.2 Test with a screen reader and with large text. Check: every control has a name and nothing is cut off.
- [ ] 2.3 Measure a folder with 100,000 entries. Check: the number is written into `design.md`.
- [ ] 2.4 Test on GNOME and KDE with Wayland. Check: focus, keys and trash work.
