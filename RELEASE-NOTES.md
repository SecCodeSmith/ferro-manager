# Release notes

## 0.1.7

Copying thousands of small files is 5 to 10 times faster.

### Changed

- Many small files are copied in groups. On our test computer, 5,000 files of 4 KB take 0.6 seconds and not 5.7. As before, a file gets its name only when it is complete and safe on the disk.
- Files that replace others, moves to another disk, and copies from and to servers are as fast as before.

### Fixed

- If another program took the name of a file during the copy, you chose to skip it, and Ferro was stopped right then, the file counted as copied. Continuing a move to another disk could then delete the original. This was very rare.

## 0.1.6

Twelve new functions for everyday work, and the Linux packages with one app are still a little smaller than before. The one with both apps grew by 2%. There was no version 0.1.5.

### New

- Find files by name or by a text inside with Alt+F7, here and on servers.
- Open `.zip`, `.tar`, `.7z` and `.rar` files like folders with Enter, and copy files out. Programs of your system unpack them, such as `unzip` and `7zip`.
- Rename many files at once: select them, press F2 and write a pattern like `Holiday ##`. You see all new names first, and one Ctrl+Z brings the old ones back.
- Select by a pattern with + and -, and invert with *. Ctrl+S jumps to a name while you type it.
- Show only some files with F9, L, L, and compare the folders of both panels with F9, P, R.
- Change permissions, owner and group with F9, A, S, and create links with F9, A, L.
- Count the size of folders with F9, A, Z.
- Keep your favourite folders with Ctrl+B, also on servers.
- Tab completes programs and files in the command line.
- Both apps are dark if the system is dark. F9, S, R still lets you choose light or dark.
- Linux: the short commands `fe` for the terminal app and `fe-ui` for the desktop app.

### Changed

- With a text in the command line, Tab completes it. Shift+Tab always switches the panel.
- Linux: Ferro now uses the SSH library of the system (libssh2). The `.deb` and `.rpm` packages install it if it is missing. With the archive, install libssh2 yourself if Ferro does not start.

### Fixed

- Linux: on KDE Plasma with the Breeze style, texts were too dark to read.
- Desktop app: a quick F8 while a large folder was still opening could move a file with the same name in the new folder to the trash, although the panel still showed the old one.

### Good to know

- Archives are only for reading, and ones with a password do not open.
- Ctrl+Z cannot undo changed permissions, and nothing on a server.
- Windows: the new functions passed the automatic checks, but nobody has tried them on a real computer yet.

## 0.1.4

Ferro can now lend its connection to a server to other programs: VS Code, every program through a drive, and your browser or player. This is off at first. Press F9, S, S to switch it on.

### New

- Open a folder of a server in VS Code with F9, C, V. VS Code needs no login of its own. The first time, Ferro asks before it adds its extension.
- Make a folder of a server a drive with F9, C, M, so that every program can use it. F9, C, U removes it.
- F3 and Enter show pictures, videos and music of a server without copying them first. The desktop app shows pictures itself, also with sharing off.
- Space selects files, like Insert.
- Both apps have arguments: `--connect` opens a server, and `--help` shows all of them.
- Linux: the package `ferro-ui` has only the desktop app.

### Fixed

- Linux: on KDE Plasma the window had no buttons to minimize, maximize and close.

### Good to know

- Drives and VS Code work only while Ferro is open.
- The terminal, the search over all files and most language tools of VS Code do not work in a folder that Ferro opens there. Map the folder as a drive and open the drive in VS Code for these.
- Linux: drives need gvfs or kio-fuse, which GNOME and KDE Plasma normally have.
- Windows: nobody has tried the drives on a real computer yet. Windows opens files on them only up to 50 MB.

## 0.1.3

The downloads for Linux are smaller. The ones with only the terminal app are now below 1 MB. Ferro works as before.

### Good to know

- Linux: Ferro now uses the SQLite of the system. The `.deb` and `.rpm` packages install it if it is missing. With the archive, install SQLite 3 yourself if Ferro does not start.
- Linux: the archives are now `.tar.xz` files instead of `.tar.gz`.
- Windows: there is nothing new for people who use it.

## 0.1.2

Ferro now also runs on Windows 10 and 11, with the desktop app and the terminal app in one installer. The Windows version is new and was tested only on test computers so far: use copies of your files first.

### New

- Windows: an installer with both apps that needs no administrator, and a `.zip` file with only the terminal app.
- Windows: the trash is the Recycle Bin, so Explorer can restore what Ferro deleted, and Ferro what Explorer deleted.
- Linux: `.deb` and `.rpm` packages. Each one has both apps and puts the desktop app in the menu.

### Good to know

- Windows: hidden extra data of a file (alternate data streams) is lost without a message when the file is copied or moved to another drive, except the mark that it was downloaded.
- Windows: a copy gets the permissions of its new folder.
- Windows: the installer is not signed, so Windows warns about an unknown publisher.
- Windows: commands do not run in network folders such as `\\server\share`. Give the share a drive letter first.
- The packages for Linux are not signed either. The README says how to install them.

## 0.1.1

- Test the sign-in again (temporary)
- Fix a test that depended on the order of the trash
- Show what GitHub says about the run (temporary)
- Test the sign-in of Claude (temporary)
- Sign Claude in with the identity of the run instead of a stored key
- Show deleting on a server and the closing question in the README
- Move and delete on servers, and ask before closing with an open file
- Rename, create folders, view and edit on servers
- Add rename, new folder, view and edit
- Report the end of a job in one step and flush more often
- Show both apps in the README
- Point to the repository
- Add own keys for every command
- Add Ferro, a light two-panel file manager for Linux

## 0.1.0

The first version of Ferro, a light two-panel file manager for Linux, for the desktop and for the terminal. It is for testing: use copies of your files.

### New

- Copy, move, trash and delete with progress. Nothing is overwritten without a question.
- Rename, create folders, and view and edit files, here and on servers: F2, F7, F3 and F4.
- Undo, a history of the last 30 days, and clean-up after a crash.
- Open servers over SSH, work with files there as on your computer, and manage your SSH keys.
- Menus with F9 and one letter, so that everything works without a mouse.
- Your own keys for every command: F9, S, Y.
- A command line for `cd` and other commands.

### Good to know

- On servers nothing can be undone, and deleting is permanent.
