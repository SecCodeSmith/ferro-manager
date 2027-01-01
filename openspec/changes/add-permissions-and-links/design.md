# Design

## Decisions

### 1. An empty field changes nothing

Every choice starts with "as it is", and shows the value of now behind it. The fields for the number, the owner and the group start empty and show the value of now as a hint. So only what the person sets is changed. This matters most for everything inside a folder: a new owner must not also give every file the permissions of the folder. It also needs no extra rule for items with different values.

### 2. Three choices and one number

Nine check boxes do not fit in 24 lines. Each of the three choices is changed with one key, and the number is for people who know it. The number goes before the choices.

### 3. Folders are opened, files are run

The same bit means "open" for a folder and "run" for a file. A folder that can be read but not opened helps nobody, so the choices always give both. If everything inside is changed, this is also true for the number, and a file inside can be run only if it could be run before.

### 4. Special bits

A number with three digits and the choices keep setuid, setgid and sticky. A number with four digits sets them. A file inside a folder never gets one, because `2775` is meant for the folders. When a file gets another owner, Linux takes setuid and setgid away, so that nobody gets a program that runs with the rights of the new owner. Ferro does not give them back, except for a number with four digits.

### 5. No link leads out

On Linux every item is opened without following a link and with `O_PATH`, starting from its open folder. It is checked and changed through this handle, so an item that is swapped meanwhile does not matter. `/proc` is needed for it.

SFTP has no such handles, and its request to change an item follows links. Ferro looks at each item just before it is changed. Somebody who can write in the same folder of the server could swap an item between the two requests. This cannot be closed with SFTP version 3.

### 6. The order inside a folder

Usually a folder is changed first and then its content, because the new permissions may be what makes it readable. If its owner could not open it any more afterwards, its content comes first.

### 7. Names of users and groups

`/etc/passwd` and `/etc/group` are read, here or on the server. For other names on this computer `getent` of the system is asked. Numbers always work.

### 8. Links on servers

The SFTP standard and OpenSSH have the two paths of this request in different orders. Ferro uses the one of OpenSSH, as most servers do. Version 1.11.0 of libssh2, which Ubuntu 24.04 has, reads the answer wrong: it reports an error for links that were made. So Ferro does not use the answer. It looks whether the name is free before, and whether the link is there afterwards.

### 9. Mistakes are seen before anything changes

A wrong number is refused at once. A name that nobody has is found in the background, and then the same form comes back with what the person wrote.

## Open Questions

None.
