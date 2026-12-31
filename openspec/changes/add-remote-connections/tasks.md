# Tasks

## 0. Approval

- [ ] 0.1 The owner reviews the first version, answers the open questions and accepts this change. Check: the answers are written into `design.md`.

## 1. Library

- [x] 1.1 Settings, host keys and login. Check: tests with a real OpenSSH server.
- [x] 1.2 Create, import, protect and allow keys. Check: tests, and `ssh-keygen` reads the results.
- [x] 1.3 Copy in both directions. Check: tests with a real OpenSSH server, including a killed server.

## 2. Interface

- [x] 2.1 Menu on F9, connection windows and key window. Check: seen in the running app.
- [x] 2.2 A server in a panel and copying with F5. Check: seen in the running app.

## 3. Before it is finished

- [ ] 3.1 Automatic interface tests for `connection-menu`.
- [ ] 3.2 Test with servers other than OpenSSH.
- [ ] 3.3 Measure the speed on a slow network. Check: the numbers are written into `design.md`.
