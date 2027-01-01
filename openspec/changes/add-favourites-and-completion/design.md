# Design

## Decisions

### 1. Favourites are settings

They are a table in `settings.toml`, so both apps share them. Each name has a path, and then the name of the connection if there is one. The changed keys have the same form, so this needs almost no new code:

```toml
[favourites]
Photos = ["/home/anna/Photos"]
Website = ["/srv/www", "Web server"]
```

A file without the table keeps working. An entry without a path is left out of the window and stays in the file. Text that is no TOML is handled like before: the file is never overwritten, and the person is told.

### 2. A favourite knows the name of the connection, not the address

The address, the user and the key stay in one place. If the connection gets another name, its favourites have to be added again, and Ferro says so.

### 3. Only a favourite decides about its folder

The folder is remembered until the server is connected. Every other way to open a server forgets it first. So a cancelled favourite cannot send a later normal opening to the wrong folder.

### 4. Favourites are in Places, but are no buttons

The row of buttons above a panel has room only for disks and servers.

### 5. The written word is read as the shell reads it, and written anew

Quotes and escapes are taken away for the search. The result gets the quotes that the shell needs. For a folder the cursor stays before the last quote, so that the person can go on. The `~` stays outside of the quotes, because the shell would not know it there. `cmd` does not know it at all, so on Windows a command gets the whole path.

### 6. Tab waits 300 ms at most

Reading happens on another thread. What was found until then is used, because one slow folder in `PATH` must not stop everything. Without anything the person is told.

### 7. Names that cannot be typed are left out

These are names with control characters or unknown bytes. They would become other names in the line.

## Open Questions

None.
