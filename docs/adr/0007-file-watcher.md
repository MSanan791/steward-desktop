# ADR 0007: Watching folders with `notify` on Windows

- **Status:** proposed
- **Date:** 2026-12-17
- **Task:** M0 S5 ([m0-design.md](../m0-design.md)); spike in `spikes/s5-watcher/`

## Question

Does `notify` 9.0.0 report create, rename (old and new name), modify and
delete on Windows, and does a burst of 10,000 files either arrive in full or
say that something was lost?

## Result

**Yes, S5 passes. `notify` is kept, with a rescan on its overflow event.** The
fallback (our own `ReadDirectoryChangesW` wrapper) is not needed. Three facts
shape M1:

1. A rename arrives as two events, old name then new name, next to each
   other. `notify` does not pair them; the app pairs adjacent events.
2. A lost batch arrives as one event with no path and the `Rescan` flag. The
   app must then re-read the whole watched folder.
3. Renaming or moving the **watched folder itself** is not reported at all,
   and later changes inside it are reported under its old path. The app must
   also watch the parent folder (non-recursively) to notice this.

## Evidence

Windows 11 (10.0.26300), local NTFS, Rust 1.99.0, `notify` 9.0.0 with default
features off. 8 tests, all passing: `cargo test` in the spike directory. Every
test works in its own folder under Cargo's target directory and waits for an
expected event, with a 10-second limit, rather than sleeping.

| Case | Observed |
|---|---|
| New file | `Create(File)` with its path |
| Append to a file | `Modify(Any)` |
| Delete a file | `Remove(Any)`: the file is gone before `notify` can see whether it was a file or a folder |
| Rename a file | `Modify(Name(From))` with the old path, then `Modify(Name(To))` with the new path, as consecutive events |
| Rename a folder inside the watch | The same pair. `notify`'s documentation says Windows "may emit no event for a directory rename"; for a folder inside the watched tree, it did |
| New subfolder, then a file inside it | `Create(Folder)`, then `Create(File)` for the file: new subfolders are covered by the recursive watch |
| 10,000 files written as fast as possible | All 10,000 reported, no rescan, in each of 4 runs (about 14 s per run, most of it writing the files) |
| 10,000 files while the event handler is blocked | One file reported, then an event with no path and `Flag::Rescan`. The overflow is detected |
| Watched folder deleted | `Remove(Any)` for its contents, then `Remove(Folder)` for the folder itself; no error |
| Watched folder renamed, then a file created inside it | No event for the rename. The file is reported as `Create(Any)` under the **old** folder path, and no event names the new path |

The suite also passes when the tests run in parallel.

### What the sources say

- [ReadDirectoryChangesW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw)
  (Microsoft): Windows keeps one buffer per directory handle; changes between
  calls are queued there. "If the buffer overflows ... the entire contents of
  the buffer are discarded and the lpBytesReturned parameter will be zero."
  It may instead fail with `ERROR_NOTIFY_ENUM_DIR`, in which case "you should
  compute the changes by enumerating the directory or subtree".
- `notify` 9.0.0 source (`src/windows.rs`): a 64 KiB buffer; both overflow
  signals above become one `EventKind::Other` event with `Flag::Rescan` and no
  path; rename old and new names map to `RenameMode::From` and `To`, with no
  tracker to pair them.
- `notify` 9.0.0 documentation (`src/lib.rs`, "Changes to watched paths"): on
  Windows a renamed watched directory keeps the old object and old paths; a
  deleted one ends the watch. The test above confirms the rename case.

## Requirements for M1

1. On an event with `need_rescan()`, re-read the whole watched folder and
   replace the view's contents; never patch the view from later events alone.
2. Pair a rename from adjacent `From` and `To` events. If a `From` is not
   followed by a `To` (the item left the watched tree), treat it as a removal.
   That case was not tested here; M1 tests it.
3. Do not trust the kind on `Remove` events (`Any`); the view already knows
   what the item was.
4. Watch the open folder's parent non-recursively as well. When the parent
   reports the open folder renamed or removed, drop the old watch and follow
   or close the view. Until then, events from the old watch carry stale paths.
   A non-recursive parent watch was not tested here; M1 tests it.
5. Keep the event handler short: hand events to a channel and return, so
   Windows' buffer is drained. A slow handler is what produced the overflow.

## Not covered

- Network shares (where Windows limits the buffer to 64 KiB, the size `notify`
  uses), OneDrive placeholders, FAT32 and exFAT, USB drives.
- Changes made by other users or by elevated processes.
- How large a burst overflows without a blocked handler; 10,000 did not.
- Event latency under load, and CPU cost of watching a large tree.
- A rename of the watched folder's parent, or of a folder above it.
