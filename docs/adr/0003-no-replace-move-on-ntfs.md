# ADR 0003: A move that never overwrites, on NTFS

- **Status:** proposed
- **Date:** 2026-12-16
- **Task:** M0 S3 ([m0-design.md](../m0-design.md)); spike in `spikes/s3-no-replace-move/`

## Question

Does `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` fail when the target
exists, for files and folders, leaving the source untouched?

## Result

**Yes. S3 passes**, with one exception the engine must handle: a target that is
a hard link to the source. The fallback (a lock) is not needed.

`ops` will move and rename with `MoveFileExW(from, to, 0)`. It must not use
`std::fs::rename`, which replaces an existing file.

## Evidence

Windows 11 (10.0.26300), local NTFS volume, Rust 1.99.0. 16 tests, all passing:
`cargo test --release` in the spike directory.

| Source | Target | Outcome |
|---|---|---|
| File or folder | Free name | Moved |
| File | Existing file | `ERROR_ALREADY_EXISTS` (183), both untouched |
| File | Existing read-only file | 183, both untouched |
| File | Existing file, name differs only in case | 183, both untouched |
| File | Existing folder, empty or not | 183, both untouched |
| Folder | Existing folder, empty or not | 183, both untouched |
| Folder | Existing file | 183, both untouched |
| File | Existing junction, live or dangling | 183, source untouched |
| File | Same file, new casing (`report.txt` to `Report.txt`) | Renamed |
| **File** | **Existing hard link to the same file** | **Returns success and removes the source name** |
| 8 files at once | The same free name, 5,000 rounds | Exactly one winner every round; all losers got 183 with their file intact |
| Control: `std::fs::rename` | Existing file | **Target overwritten** |

Microsoft's [MoveFileExW reference](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw)
describes the replace flag but does not state the error without it, atomicity,
or the hard-link case. Those rows rest on these tests only.

## Requirements for M2

1. Before a move, if the target exists and is the same file as the source
   (volume and file ID) under a name that is not just a re-casing of the source
   name, refuse. Otherwise the move "succeeds" by dropping a name, and Undo
   would then remove a name that existed beforehand. This gets its own test.
2. Never pre-check with `Path::exists()` to decide a name is free: it reports a
   dangling junction as absent. Let the move itself refuse.
3. Treat 183 as the name-clash result.

## Not covered

Moves across volumes (`MOVEFILE_COPY_ALLOWED` is a copy plus delete and needs
its own design), SMB shares, FAT32 and exFAT, per-directory case sensitivity,
and behaviour on power loss.
