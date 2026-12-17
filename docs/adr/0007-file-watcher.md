# ADR 0007: Watching folders with `notify` on Windows

- **Status:** proposed
- **Date:** 2026-12-17
- **Task:** M0 S5 ([m0-design.md](../m0-design.md)); spike in `spikes/s5-watcher/`

## Question

Does `notify` 9.0.0 report create, rename (old and new name), modify and
delete on Windows, and does a burst of 10,000 files either arrive in full or
say that something was lost?

## Result

**Yes, S5 passes. `notify` is kept, with Windows extended information turned
on and a rescan whenever the view may have missed something.** The fallback
(our own `ReadDirectoryChangesW` wrapper) is not needed. Four facts shape M1:

1. A rename **within one folder** arrives as two adjacent events, old name
   then new name; `notify` does not pair them. A move **between folders**,
   into the watch or out of it, arrives as a plain remove and create, never
   as a rename pair.
2. Changes can be lost in three ways, and only the first says so in an event:
   an overflow (a pathless event with the `Rescan` flag); a watch that ends on
   a read error (one `Err`, then silence) or on the watched folder's removal
   (a `Remove` of that folder, then silence); and changes made before the watch
   starts (nothing at all).
3. Renaming or moving the **watched folder itself** is not reported, and later
   changes inside it are reported under its old path.
4. By default the kind of an item (file or folder) is guessed late: `notify`
   looks at the disk when it delivers the event, so an item replaced in the
   meantime is misreported, and removals have no kind. With
   `Config::with_windows_extended_information(true)` Windows supplies the kind
   with each change, and it was right every time.

## Evidence

Windows 11 (10.0.26300), local NTFS, Rust 1.99.0, `notify` 9.0.0 with default
features off. 11 tests, all passing: `cargo test` in the spike directory, both
in parallel and one at a time. Every test works in its own folder under Cargo's
target directory and waits for an expected event, with a 10-second limit,
rather than sleeping. Every row below was observed with extended information
on, the configuration M1 ships, except the one row marked "Default".

| Case | Observed |
|---|---|
| New file | `Create(File)` with its path |
| Append to a file | `Modify(Any)` |
| Delete a file | `Remove(File)`. With the default configuration, `Remove(Any)`: Windows does not say what was removed |
| Rename a file in its folder | `Modify(Name(From))` with the old path, then `Modify(Name(To))` with the new path, as consecutive events |
| Rename a folder inside the watch | The same pair. `notify`'s documentation says Windows "may emit no event for a directory rename"; for a folder inside the watched tree, it did |
| Move a file to another folder inside the watch | `Remove(File)` at the old path and `Create(File)` at the new one; no rename events |
| Move a file out of the watch, or into it | `Remove(File)`, or `Create(File)`; no rename events |
| New subfolder, then a file inside it | `Create(Folder)`, then `Create(File)`: new subfolders are covered by the recursive watch |
| A file `x` created, deleted and replaced by a folder `x` before the event is delivered | `Create(File)`. Default: the file's creation is reported as `Create(Folder)`, which is wrong. 15 of 15 runs each |
| Delete a file and a folder | `Remove(File)` and `Remove(Folder)` |
| 10,000 files written as fast as possible | All 10,000 reported, no rescan, in every run: 5 with extended information (3 by the reviewer) and 13 without (4 by the reviewer). About 14 s each, most of it writing the files |
| 10,000 files while the event handler is held | One file reported, then an event with no path and `Flag::Rescan`. The overflow is detected |
| Watched folder deleted | `Remove(File)` for its contents, then `Remove(Folder)` for the folder itself; no error, and the watch ends |
| Watched folder renamed, then a file created inside it | No event names the folder or its new path. The file is reported as `Create(File)` under the **old** folder path |

### What the sources say

- [ReadDirectoryChangesW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw)
  (Microsoft): "When you first call ReadDirectoryChangesW, the system
  allocates a buffer to store change information"; changes between calls are
  queued there, so nothing before the first call is recorded. "If the buffer
  overflows ... the entire contents of the buffer are discarded and the
  lpBytesReturned parameter will be zero." It may instead fail with
  `ERROR_NOTIFY_ENUM_DIR`, in which case "you should compute the changes by
  enumerating the directory or subtree".
- `notify` 9.0.0 source (`src/windows.rs`):
  - a 64 KiB buffer; both overflow signals become one `EventKind::Other`
    event with `Flag::Rescan` and no path;
  - old and new names map to `RenameMode::From` and `To`, with no tracker;
  - any other read error, or a failure to re-arm the read, sends one `Err`
    and ends the watch, with no rescan (`handle_event`). Not reproduced here:
    it needs a drive or share that disconnects;
  - without extended information, a new item's kind comes from
    `std::fs::metadata` at delivery time (`notification_kind`).
- `notify` 9.0.0 `src/config.rs`: extended information is off by default.
  It needs Windows 10 1709 or later; our minimum is Windows 11 22H2.
- `notify` 9.0.0 documentation (`src/lib.rs`, "Changes to watched paths"):
  a renamed watched directory keeps the old object and old paths, and the
  advice is to watch the parent too, "assum[ing] the parent stays in place".

## Requirements for M1

1. Create the watcher with `with_windows_extended_information(true)`, and
   take the kind of an item from its event. Rename events carry no kind, so a
   renamed item keeps the kind the view already has, and an unpaired `To`
   (requirement 4) is read from disk.
2. Start the watch **before** listing the folder, so no change falls between
   the two.
3. Treat the view as possibly stale when any of these arrives: an event with
   `need_rescan()`; any `Err` from the watcher; a failed `watch()`; a
   `Remove` naming the watched folder itself (the watch has ended, with no
   `Err`). Then set the watch up again **first** and re-read the whole folder
   after, as in requirement 2. If the watch cannot be set up, show the
   folder as no longer live. Calling `watch()` again on the same path is
   safe: `notify` arms the new read before it drops the old one.
4. Pair adjacent `From` and `To` events into a rename. An unpaired `From` is
   a removal; an unpaired `To` is a creation. Moves between folders need no
   pairing: they are already a remove and a create.
5. Watch the open folder's parent non-recursively as well. When the parent
   reports the open folder renamed or removed, drop the old watch and follow
   or close the view. Until then, events from the old watch carry stale
   paths. A drive root has no parent but cannot be renamed; losing the drive
   ends the watch with an `Err` or a `Remove` of the root, both covered by
   requirement 3 (not reproduced). A rename of a folder above
   the parent is not detected; M1 accepts that and lists it as a known limit.
   The parent watch and the unpaired cases were not tested here; M1 tests
   them.
6. Keep the event handler short: hand events to a channel and return, so
   Windows' buffer is drained. A slow handler is what produced the overflow.

## Not covered

- A watch ending on an error (read from `notify`'s source, not reproduced).
- Network shares (where Windows limits the buffer to 64 KiB, the size `notify`
  uses), OneDrive placeholders, FAT32 and exFAT, USB drives.
- Changes made by other users or by elevated processes.
- How large a burst overflows without a held handler; 10,000 did not.
- Whether another change can fall between a `From` and its `To` under heavy
  concurrent writes; requirement 4's unpaired rule is safe either way.
- Whether watches on the open folder and its parent stop the user renaming
  or recycling the folders above them.
- Event latency under load, and CPU cost of watching a large tree.
