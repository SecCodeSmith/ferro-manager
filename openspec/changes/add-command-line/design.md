# Design

## Decisions

### 1. No built-in terminal

A real terminal needs VTE, a large library. The first version shows only output. Commands get no input, so they cannot wait forever for an answer that nobody can give.

### 2. A command is stopped with everything it started

It runs in its own process group. The first Ctrl+C asks it to end, the second forces it.

### 3. Earlier lines are never saved

They can hold passwords. They stay in memory until Ferro closes.

## Dependencies

- `rustix` (`process`): sends a signal to the group without unsafe code.

## Open Questions

1. Should there be a real terminal? Recommendation: **a key that opens the terminal of the desktop in this folder**, because it stays light.
2. Should commands run on servers? Recommendation: **yes, as its own change**, with the name of the server always in front of the line.
