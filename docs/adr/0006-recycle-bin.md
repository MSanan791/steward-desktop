# ADR 0006: Deleting to the Recycle Bin, and restoring the exact item

- **Status:** proposed
- **Date:** 2026-12-17
- **Task:** M0 S4 ([m0-design.md](../m0-design.md)); spike in `spikes/s4-recycle-bin/`

## Question

Can `IFileOperation` move an item to the Recycle Bin, tell us exactly which
Recycle Bin item it became, and can Undo put that item back with its times,
never replacing anything?

## Result

**Yes, S4 passes, but `IFileOperation` alone is not safe.** In four cases it
deletes permanently while the app asked to recycle, or deletes a different
file. Each was reproduced, and each is closed by one of the three guards below.
The fallback (our own metadata journal) is not needed.

How it works:

1. **Delete.** `IFileOperation::DeleteItem` with `FOFX_RECYCLEONDELETE`. Our
   progress sink's `PostDeleteItem` receives the new Recycle Bin item, whose
   file-system path is `C:\$RECYCLE.BIN\<user SID>\$R<random>.<ext>`. That
   path goes into the undo journal.
2. **Undo.** Read the matching `$I` file, check it records the same original
   path, then move `$R…` back with `MoveFileExW` without replace (ADR 0003),
   then delete `$I…`.

## Evidence

Windows 11 (10.0.26300), inside Windows Sandbox (networking off), local NTFS,
Rust 1.99.0. 19 tests, all passing. To reproduce, with Windows Sandbox turned
on: `spikes/s4-recycle-bin/run-in-sandbox.ps1`. The tests refuse to run
outside Sandbox.

### What works

| Case | Result |
|---|---|
| File deleted and restored | Back with the same content, creation and modification times |
| Three deletions of `report.txt`, restored in the order 2, 1, 3 | Each restore brought back the right content |
| Folder with a subfolder | Round-trips with its contents |
| Name with accents, Arabic script and Chinese | Round-trips |
| Hidden read-only file | Round-trips, still read-only |
| Junction | The link goes to the bin; its target is untouched; restore brings back the link |
| Restore when a new file has taken the name | Refused (183). Both files untouched, the bin entry kept |
| Restore when the original folder is gone | Fails; the bin entry is kept |
| Restore after the bin entry was emptied | Fails; nothing is created |
| Restore of an entry that records a different origin | Refused |

### Where `IFileOperation` deletes the wrong thing or deletes permanently

Each row's "Unguarded" column is a control test calling the same code with
the guards off.

| Case | Unguarded | Guarded |
|---|---|---|
| Path has the `\\?\` prefix | Rejected by the shell (`E_INVALIDARG`) | Same |
| `a.` selected, `a` next to it | **Deletes `a`**, the wrong file | Refused by guard 1; both untouched |
| Path over 260 characters | **Deleted permanently**, reported as success | Refused by guard 2; file untouched |
| "Don't move files to the Recycle Bin" setting on | Deleted permanently | Refused by guard 2; file untouched |
| File bigger than the bin's size limit | **Deleted permanently**, reported as success, with no warning beforehand | Deleted, then put back by guard 3, times intact |
| Folder bigger than the size limit | Deleted permanently | Refused by guard 2 (folders are flagged in advance; files are not) |

## Requirements for M2

1. **Guard 1, same item.** In `PreDeleteItem`, refuse unless the item's
   file-system path is exactly the one the app asked for.
2. **Guard 2, no permanent delete.** In `PreDeleteItem`, refuse unless the
   flags include `TSF_DELETE_RECYCLE_IF_POSSIBLE`.
3. **Guard 3, a safety hard link.** Before trashing a file, make a hard link
   to it beside it. If Windows then reports no Recycle Bin item and the file
   is gone, move the link back to the original name and report a failure.
   Otherwise remove the link. This is the only guard that catches the
   size-limit case.
4. **An exception to ADR 0004.** The shell rejects `\\?\` paths, so this is
   the one operation that receives an ordinary path. Guard 1 makes that safe.
5. If a delete is refused, the UI offers permanent deletion as a separate,
   confirmed action, as Explorer does. It is never automatic.
6. Undo needs no shell call; the `$I` check stops it from restoring a
   different item.
7. Each row of the second table becomes a regression test on `ops`, run in
   Sandbox.

## Risks

- The `$I` file format (version 2) and the `$R`/`$I` naming are not
  documented by Microsoft. They are stable since Windows 10 and widely relied
  on, but if a future Windows changes them, Undo of a deletion fails safely
  (it refuses) rather than restoring the wrong thing.
- Guard 3 depends on hard links, so it does not exist on FAT32 or exFAT.
- Between Windows deleting an oversized file and guard 3 putting it back, the
  name is briefly absent.

## Not covered

Other drives, USB and network drives (which have no Recycle Bin), FAT32 and
exFAT, a Recycle Bin item restored by Explorer while our journal still holds
it, Undo across a restart or sign-out, bins of other users, and files open in
another program.
