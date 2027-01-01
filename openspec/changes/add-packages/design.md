# Design

## Decisions

### 1. No packaging tool

A short script calls `dpkg-deb` and `rpmbuild`. Both are in Ubuntu, and nothing has to be downloaded and trusted.

### 2. The needed libraries are read from the programs

`dpkg-shlibdeps` and `rpmbuild` find them. A list by hand gets old.

### 3. Both apps in one package, or one app alone

`ferro` has the same programs as `ferro-ui` and `ferro-console`, so it excludes them and takes their place. The two small ones have no file in common and can be installed together.

### 4. SQLite and libssh2 of the system, and small encryption code

On Linux the apps use the SQLite and the libssh2 of the system, as they do with OpenSSL. That takes a quarter of the download away, and the system repairs security problems in it. The apps need nothing newer than the version of Ubuntu 24.04. Windows has no SQLite for programs, so there it stays inside.

Keys are read with the small versions of the encryption code. OpenSSL encrypts the files on their way, so copying is as fast as before.

### 5. A filter for programs in the downloads

`xz` has a filter that knows the jumps in programs. It makes every download about 6 % smaller and costs nothing at the start. `dpkg-deb` and `rpmbuild` cannot use it, but dpkg and rpm read it. So a script packs the files again, and `rpm -K` checks the renewed sums.

## Risks

- **Unsigned packages:** new Fedora versions refuse them without `--nogpgcheck`. The README says so.
- **Old systems:** the apps are built on Ubuntu 24.04 and need glibc 2.39. Debian 12 and RHEL 9 are too old.
