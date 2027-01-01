# Spec Delta

## Purpose

Defines how a person looks into an archive, and how Ferro cleans up after it.

## ADDED Requirements

### Requirement: An archive opens like a folder

Enter and a double click on a `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.bz2`, `.tbz2`, `.tar.xz`, `.txz`, `.tar.zst`, `.7z` or `.rar` file of this computer SHALL show its content in the panel. The person SHALL see the path of the archive and never the private folder. Unpacking SHALL run behind a window that can cancel it.

#### Scenario: Open an archive
- **WHEN** the person presses Enter on an archive
- **THEN** the panel shows its content, and the title and the prompt show the path of the archive

#### Scenario: Leave an archive
- **WHEN** the person goes up from the top of an archive, or writes `cd ..` there
- **THEN** the panel shows the folder with the archive, and after going up the cursor is on it

#### Scenario: Take files out of an archive
- **WHEN** the person copies items of an archive to the other panel
- **THEN** they are copied like from every other folder

#### Scenario: Open an archive again
- **WHEN** the person opens an archive that did not change since the last time
- **THEN** it is not unpacked again. A changed one is

#### Scenario: Archive names with special signs
- **WHEN** the name of an archive has spaces, `*`, `[`, `:` or a `-` at the beginning
- **THEN** exactly this archive is opened

#### Scenario: Cancel the unpacking
- **WHEN** the person cancels, or Ferro closes, while an archive is unpacked
- **THEN** the program is stopped, and the unfinished folder is removed

#### Scenario: Remember the folder with the archive
- **WHEN** Ferro remembers the last folders and a panel shows an archive
- **THEN** it remembers the folder with the archive

### Requirement: An archive is only for reading

Ferro MUST refuse every command that would change an archive, in every way to start it, and SHALL say: "An archive can only be read. Copy files out of it first."

#### Scenario: Change something in an archive
- **WHEN** the person moves, renames, edits, deletes or creates something in an archive, or changes permissions there
- **THEN** nothing changes, and the message appears

#### Scenario: An archive as the target
- **WHEN** the other panel shows an archive, and the person copies or moves something
- **THEN** nothing changes, and the message appears

### Requirement: Archives that do not open

Ferro SHALL say in one clear message why an archive does not open.

#### Scenario: A program is missing
- **WHEN** no installed program can unpack the archive
- **THEN** the message names a program to install

#### Scenario: A damaged archive
- **WHEN** an archive cannot be read completely
- **THEN** Ferro asks whether to show what could be read, or says that it cannot be opened if that is nothing

#### Scenario: An archive with a password
- **WHEN** an archive needs a password
- **THEN** the message says that Ferro cannot open it, and no program asks for the password

#### Scenario: The disk gets full while unpacking
- **WHEN** less than 200 MB are free
- **THEN** unpacking stops, the unfinished folder is removed, and the message names the reason

#### Scenario: An archive on a server
- **WHEN** the person presses Enter on an archive on a server
- **THEN** the message says to copy it to this computer first

### Requirement: Content of an archive is not trusted

An archive MUST NOT write or lead to a place outside of its own folder.

#### Scenario: Links and rights in an archive
- **WHEN** an archive has links that lead out of it, folders without rights, programs with special rights, pipes or devices
- **THEN** the links are not followed, the folders open, the special rights are gone, and pipes and devices are left out

### Requirement: Nothing stays behind

Ferro SHALL remove the unpacked files when it closes, and those of a crash at its next start. It MUST NOT remove those of another Ferro that is running, and MUST NOT follow links when it removes something.

#### Scenario: Unpacked files are removed
- **WHEN** Ferro closes
- **THEN** its unpacked files are gone, also folders without rights, and the targets of links are still there

#### Scenario: Unpacked files after a crash
- **WHEN** Ferro starts after a crash, while another Ferro has an archive open
- **THEN** the files of the crash are removed, and those of the other Ferro stay
