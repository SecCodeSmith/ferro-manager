# Design

## Decisions

### 1. No library for arguments

There are five options. A library such as `clap` would add several hundred kilobytes to each app.

### 2. A new address is never opened at once

`--connect` opens a saved connection directly. Another address appears in the form for an SSH link, where the person chooses how to log in. So the first contact with a server always needs a decision.

### 3. A missing folder keeps its panel

The panel tells that the folder is not there. Leaving it out would show the second folder in the wrong panel.
