# Design

## Decisions

### 1. No packaging tool

A short script calls `dpkg-deb` and `rpmbuild`. Both are in Ubuntu, and nothing has to be downloaded and trusted.

### 2. The needed libraries are read from the programs

`dpkg-shlibdeps` and `rpmbuild` find them. A list by hand gets old.

### 3. One package at a time

Both packages have `/usr/bin/ferro-console`, so they exclude each other. Installing one takes the place of the other.

### 4. SQLite of the system, and small encryption code

On Linux the apps use the SQLite of the system, as they do with OpenSSL. That takes a quarter of the download away, and the system repairs security problems in it. The apps need nothing newer than the version of Ubuntu 24.04. Windows has no SQLite for programs, so there it stays inside.

Keys are read with the small versions of the encryption code. OpenSSL encrypts the files on their way, so copying is as fast as before.

## Risks

- **Unsigned packages:** new Fedora versions refuse them without `--nogpgcheck`. The README says so.
- **Old systems:** the apps are built on Ubuntu 24.04 and need glibc 2.39. Debian 12 and RHEL 9 are too old.
