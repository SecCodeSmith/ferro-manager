# Design

## Decisions

### 1. No packaging tool

A short script calls `dpkg-deb` and `rpmbuild`. Both are in Ubuntu, and nothing has to be downloaded and trusted.

### 2. The needed libraries are read from the programs

`dpkg-shlibdeps` and `rpmbuild` find them. A list by hand gets old.

### 3. One package at a time

Both packages have `/usr/bin/ferro-console`, so they exclude each other. Installing one takes the place of the other.

## Risks

- **Unsigned packages:** new Fedora versions refuse them without `--nogpgcheck`. The README says so.
- **Old systems:** the apps are built on Ubuntu 24.04 and need glibc 2.39. Debian 12 and RHEL 9 are too old.
