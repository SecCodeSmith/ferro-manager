# Add Windows

Status: **in work**. The owner asked for a Windows version, with an installer that is open source.

## Why

Ferro runs only on Linux. People who use both systems want the same file manager on both.

## What Changes

- Both apps run on Windows 10 and 11 (64-bit), with the same menus and keys.
- Every release has an installer with both apps, and a `.zip` with only the app for the terminal.
- The same promise holds: no file is lost, even if Ferro is killed in the middle of a job.

## Capabilities

### New Capabilities

- `windows`: what is different on Windows.

## Out of scope

- A signature for the installer. It needs a certificate that costs money each year, so Windows warns about an unknown publisher.
- Windows on ARM, and Windows versions before 10.

## Impact

- New dependencies only on Windows: `winapi-util` and `winsafe` (both MIT). `unsafe` stays forbidden in Ferro.
- The installer is built with NSIS (zlib licence). It is a tool and not part of Ferro.
