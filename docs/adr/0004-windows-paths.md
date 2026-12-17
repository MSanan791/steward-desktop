# ADR 0004: All file operations use verbatim (`\\?\`) paths

- **Status:** proposed
- **Date:** 2026-12-16
- **Task:** M0 S6 ([m0-design.md](../m0-design.md)); spike in `spikes/s6-paths/`

## Question

Do long paths, UNC paths, reserved names, trailing dots and case-only renames
behave as the engine will assume?

## Result

**Not with ordinary paths. They do with verbatim paths.** Ordinary Win32 path
parsing can make an operation hit a different file, or report success and write
nothing. We take the fallback the design note named: `platform` converts every
path to its `\\?\` form before any file operation.

## Evidence

Windows 11 (10.0.26300), local NTFS, Rust 1.99.0, `LongPathsEnabled` = 1. 15
tests, all passing: `cargo test` in the spike directory.

| Case | Ordinary path | Verbatim path |
|---|---|---|
| Path over 300 characters, `std::fs` | Works | Works |
| Same, `MoveFileExW` called directly | `ERROR_PATH_NOT_FOUND` (3), even with `LongPathsEnabled` = 1 | Works |
| Write to `a.` or `a ` when `a` exists | **Overwrites `a`** | Writes only `a.` or `a ` |
| Delete `a.` when `a` and `a.` both exist | **Deletes `a`** and leaves `a.` | Deletes only `a.` |
| Write to `NUL` or `nul` in a folder | **Returns success, no file is created** | Creates a real file |
| `fs::copy` to `NUL` in a folder | **Returns `Ok(4)`, nothing is copied** | Copies the file |
| `NUL.txt`, `NUL.tar.gz` | Ordinary files | Not tested |
| `CON`, `CON.txt`, `PRN`, `AUX`, `COM1`, `COM1.txt`, `LPT1` in a folder | Resolve as ordinary paths (resolution only, not opened) | Not tested |
| UNC move to a free name, and onto an existing file | Moves; refuses with 183 | Same, via `\\?\UNC\` |
| Folder renamed `photos` to `Photos` | Renames | Not tested |

UNC was tested against this machine's own `\\localhost\C$` share only.

Microsoft's [Naming Files, Paths, and Namespaces](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file)
says `NUL.txt` is equivalent to `NUL`. On this build it is not. Reserved-name
handling has changed between Windows releases, so no rule below depends on
which names are reserved.

## Requirements for M2

1. `ops` receives only verbatim paths, produced in one place in `platform`
   (`\\?\C:\...`, `\\?\UNC\server\share\...`). One exception, the path
   handed to the shell to recycle an item: see ADR 0006.
2. A name read from a directory listing is joined to its verbatim parent as is.
   It is never round-tripped through `std::path::absolute` or any other Win32
   normalisation, which would strip trailing dots and spaces.
3. Names the user types (new folder, rename) are validated in the UI: reject
   reserved names and trailing dots or spaces, because Explorer and many other
   programs cannot handle the result.
4. A move implemented as copy then delete (other volumes) verifies the copy
   exists before deleting the source. A success return alone is not proof.
5. Each bold row above becomes a regression test on `ops`.

## Departure from the design note

S6 asked for the `windows` crate to be tried as well as `std::fs`. That crate is
not yet an approved dependency, so the Win32 call was declared directly (the
S3 spike's wrapper). It is the same function the crate binds.

## Not covered

Remote SMB servers, mapped drives, other Windows builds including 22H2,
opening reserved device names other than `NUL`, and whether Explorer or the
Recycle Bin APIs accept verbatim paths (S4 must check the latter).
