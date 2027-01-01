# Design

## Decisions

### 1. F9 cannot be changed

Everything can be reached with F9 and letters. So nobody can lose a command by changing keys.

### 2. One list of commands for both apps

`bindings.rs` in `ferro-common` has the commands and their default keys. The apps only translate a key into a `Chord` and run the command that it belongs to.

### 3. A key in use is refused

Taking a key away silently would leave another command without one. The window names the other command instead.

### 4. The file has only the changes

Later versions can add commands and default keys. A chosen key goes before a default one.

## Open Questions

1. Should there be ready sets of keys, for example like in Total Commander? Recommendation: **later**, if somebody asks.
