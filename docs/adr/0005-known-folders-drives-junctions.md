# ADR 0005: Known folders, drives, hidden files and junctions

- **Status:** proposed
- **Date:** 2026-12-17
- **Task:** M0 S8 ([m0-design.md](../m0-design.md)); spike in `spikes/s8-windows-places/`

## Question

Can we get the sidebar's folders and drives as Windows sees them, and tell
hidden files, system files and junctions apart safely?

## Result

**Yes, with two Win32 calls and `std`.** `SHGetKnownFolderPath` for folders,
`GetLogicalDrives` for drive letters, and `std::fs` for attributes and
junctions. One trap for the engine: `Path::is_dir()` follows junctions.

## Evidence

Windows 11 (10.0.26300), local NTFS, Rust 1.99.0. 13 tests, all passing:
`cargo test` in the spike directory.

| Question | Observed |
|---|---|
| Desktop, Documents, Downloads, Music, Pictures, Videos via `SHGetKnownFolderPath` | All six identical to the paths the Explorer shell object (`Shell.Application`) returns |
| Drive letters via `GetLogicalDrives` | Identical to WMI `Win32_LogicalDisk` |
| What makes a file hidden | `FILE_ATTRIBUTE_HIDDEN` (0x2). A leading dot does not |
| System files | `FILE_ATTRIBUTE_SYSTEM` (0x4), independent of hidden |
| Does `fs::read_dir` return hidden files | Yes. Filtering them is the app's job |
| Is a junction recognisable | Yes: `symlink_metadata` reports `is_symlink()` and `FILE_ATTRIBUTE_REPARSE_POINT` |
| `Path::is_dir()` on a junction | **True.** A recursive walk using it counted one file twice |
| Same walk using `DirEntry::file_type()` | Counted it once |
| Moving a junction | Moves the link; the target is untouched |
| `fs::remove_dir` on a junction | Removes the link; the target's contents remain |
| `fs::remove_dir_all` on a folder containing a junction to outside it | Does not reach through; the outside files remain |

## Requirements for later phases

1. **M2:** every recursive operation (size, copy, search, delete planning)
   decides whether to descend from `DirEntry::file_type()` or
   `symlink_metadata`, never from `Path::is_dir()` or `fs::metadata`. Regression
   test with a junction, including one that points at its own parent.
2. **M3:** the sidebar resolves its folders with `SHGetKnownFolderPath`, never
   by joining names onto the profile path, since Windows lets these folders be
   relocated.
3. **M3:** "Show hidden files" filters on the hidden attribute. System files get
   their own, stricter treatment, as Explorer does.

## Not covered

- Symbolic links: creating them needs elevation or Developer Mode, and neither
  was available. They must be tested before M2 ships recursive operations.
- OneDrive placeholder files and other reparse points.
- Redirected known folders, network and removable drives, drives without a
  letter, and volume labels or free space.
- How Explorer's window renders any of this; the comparisons are against the
  shell object and WMI, not the UI.
