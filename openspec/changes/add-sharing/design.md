# Design

## Decisions

### 1. One small web service on this computer

Drives, VS Code, browsers and players all speak HTTP. Ferro answers on `127.0.0.1` with a port that the system chooses, and only after the person used one of these functions. Drives use WebDAV, which every system can mount without a driver of ours.

### 2. Who may ask

Every address has a random secret. On Linux Ferro also looks up who owns the other end and refuses other people. Requests that a web page sends are refused by their `Host` and `Origin`. A picture or video gets an address of its own, which only reads that file. So a browser never learns the secret of the whole server.

### 3. Nothing half written

A file that another program sends is collected on this computer first. Only a complete one goes to the server, in the same safe way as after F4.

### 4. The extension is inside Ferro

Ferro packs the extension itself, so its version always fits. It is installed only after a question. Releases also have it as a file, for computers where Ferro cannot find VS Code.

### 5. Short names for drives

Linux gives these drives long names. Ferro makes a link in the folder `Ferro` in the home folder, and removes it with the drive.

### 6. A switch in the settings

Sharing opens a door to the servers, so it is off at first. F9, S, S switches it on. Pictures in the desktop app and files of this computer work without it, because they need no door. `--share` is a clear wish of the person and works for one start.

## Limits

- VS Code can search, run terminals and use most language tools only for files of this computer. The drive is the answer for these.
- Windows opens files of such a drive only up to 50 MB unless its settings are changed.
