# Tasks

Rule: write the test for a scenario first, see it fail, then write the code. Tick a task only after its check passes.

## 0. Approval

- [ ] 0.1 The owner answers the two open questions in `design.md` and accepts this change. Check: the answers are written into `design.md` and the specs. *Open: the recommendations were used.*

## 1. Test tools

- [x] 1.1 Helper that builds file trees with links, sparse files, attributes and names that are not UTF-8. Check: its own tests pass.
- [x] 1.2 Fault points and the kill-test program. Check: a deliberately broken copy is detected.
- [ ] 1.3 CI images for ext4, Btrfs, XFS and exFAT, and a small `tmpfs`. Check: an empty test runs on each. *ext4, Btrfs, XFS and `tmpfs` pass with `scripts/test-filesystems.sh`. exFAT is prepared but was never run.*

## 2. Journal

- [x] 2.1 Create and open the journal, private mode, step records. Check: `job-journal` scenarios for creation and write failure.
- [x] 2.2 Job locks and several processes. Check: the second-window scenario.
- [x] 2.3 Remove finished jobs after 30 days. Check: the old-jobs scenario.

## 3. Planning and jobs

- [x] 3.1 Plan a job without changing files. Check: planning and refusal scenarios.
- [x] 3.2 Worker threads, progress, pause and cancel. Check: `job-control` scenarios.
- [x] 3.3 Check items again before each step. Check: the replaced-source scenario.

## 4. Copy

- [x] 4.1 Copy one file with a temporary name and exclusive rename. Check: complete-copy and no-overwrite scenarios.
- [x] 4.2 Keep details, sparse regions and links. Check: details and links scenarios.
- [x] 4.3 Folders, merging and special files. Check: the matching scenarios.
- [ ] 4.4 Fallbacks for file systems without exclusive rename. Check: the same tests pass on exFAT, or follow the answer to open question 1. *Tested by simulating the missing calls, not on a real exFAT disk.*

## 5. Trash and move

- [ ] 5.1 Move to trash and restore. Check: `file-deletion` scenarios, and GNOME Files or Dolphin shows the item correctly. *The scenarios pass. Nobody looked at it in GNOME Files or Dolphin yet.*
- [x] 5.2 Move inside one file system and between file systems. Check: move scenarios.
- [x] 5.3 Overwrite through trash. Check: overwrite scenarios.
- [x] 5.4 Permanent delete with confirmation. Check: permanent-delete scenarios.

## 6. Recovery and undo

- [x] 6.1 Recover interrupted jobs. Check: recovery scenarios at every fault point.
- [x] 6.2 Undo. Check: undo scenarios.

## 7. Finish

- [x] 7.1 Kill test with 1,000 runs. Check: no file is lost.
- [ ] 7.2 Measure 10,000 small files and one 10 GB file. Check: the numbers are written into `design.md`. *Small files are measured; the large file had 4 GB.*
- [x] 7.3 Every scenario has a test that names it. Check: a script compares the specs with the tests.
- [ ] 7.4 `npm run spec`, `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` pass. Then archive the change. *All pass. Archiving waits for the owner.*
