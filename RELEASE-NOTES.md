# Release notes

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
