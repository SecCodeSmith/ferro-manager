# Design

## Decisions

### 1. Programs of the system unpack the archive

Like in Midnight Commander, this keeps Ferro small, and the system keeps these programs safe and new. The whole archive goes into a private folder in the folder of the journal (`archives/<new name>/x/<name of the archive>`), and the panel shows that folder. So copy, view and find need no code of their own.

| Type | Linux, the first one that is installed | Windows |
| --- | --- | --- |
| `.tar`, `.tar.gz`, `.tgz`, `.tar.bz2`, `.tbz2`, `.tar.xz`, `.txz`, `.tar.zst` | `tar` | `System32\tar.exe` |
| `.zip` | `bsdtar`, `unzip`, `7zz`, `7z` | the same |
| `.7z` | `7zz`, `7z`, `bsdtar` | the same |
| `.rar` | `unrar`, `7zz`, `bsdtar`, `7z` | the same |

The first bytes of a tar file tell how it is compressed, because some browsers unpack a download and keep its name.

### 2. Nothing from outside is on the command line

The program starts in the new folder and gets the archive as its input, or over a link with a fixed name. There is no shell. So a name with `-`, `:`, `*` or a line break cannot mean anything. Each program gets a password that is surely wrong, so none asks for one.

### 3. What can be in the folder

The programs run without options that allow absolute paths, `..`, owners or special rights. Afterwards Ferro walks through the folder without following links: the person can open every folder and read every file, no program has special rights (setuid), and pipes and devices are removed.

Links stay, because a copy of the archive needs them. A link that leads out of the archive is never followed: Ferro does not open it, and a copy contains the link itself. On Windows links with a whole path are left out, because even a look at them can send the login of the person to another computer.

### 4. A list connects the private folder with the archive

`tools/archive.rs` knows which folder belongs to which archive. Titles, the path, the prompt, `cd` and the way up use it, so nobody sees the private folder. The private folder has the name of the archive, so most texts are right without it.

### 5. One place stops changes

`archive::refuses` knows the commands that change files. Each app asks it where all its keys, menus and buttons meet. Commands that the person types may run there. They change only the unpacked files.

### 6. Cleaning up

Each unpacked folder has a lock file that Ferro holds. When Ferro closes, it removes its folders after the jobs ended. At the start it removes the folders whose lock is free, which a crash left behind. Creating a folder and looking for free ones use one more lock, so a folder that is just being created is safe.

## Risks

- A large archive needs its unpacked size on the disk, and time. Ferro stops when less than 200 MB are free.
- An interrupted copy out of an archive cannot continue after a crash, because the unpacked files are gone. Open the archive and copy again.
