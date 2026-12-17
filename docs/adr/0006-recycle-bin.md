# ADR 0006: Deleting to the Recycle Bin, and restoring the exact item

- **Status:** proposed
- **Date:** 2026-12-17
- **Task:** M0 S4 ([m0-design.md](../m0-design.md)); spike in `spikes/s4-recycle-bin/`

## Question

Can `IFileOperation` move an item to the Recycle Bin, tell us exactly which
Recycle Bin item it became, and can Undo put that item back with its times,
never replacing anything?

## Result

**Yes, S4 passes, with two guards and one flag.** Used naively, `IFileOperation`
deletes permanently or deletes a different file in five cases, while reporting
success. Each case was reproduced and each is closed below. The fallback (our
own metadata journal) is not needed.

How it works:

1. **Delete.** `IFileOperation::DeleteItem` with `FOFX_RECYCLEONDELETE`. Our
   progress sink's `PostDeleteItem` receives the new Recycle Bin item, whose
   file-system path is `C:\$RECYCLE.BIN\<user SID>\$R<random>.<ext>`. That
   path goes into the undo journal.
2. **Undo.** Read the matching `$I` file, check it records the same original
   path, then move `$R…` back with `MoveFileExW` without replace (ADR 0003),
   then delete `$I…`.

## Root cause of the permanent deletions

`FOF_NO_UI` includes `FOF_NOCONFIRMATION`, which Microsoft defines as "Respond
with Yes to All for any dialog box that is displayed". When an item is too big
for the Recycle Bin, Windows asks whether to delete it permanently, and that
flag answers Yes. `FOF_WANTNUKEWARNING` "partially overrides" it. With that
flag, Windows asks, and "No" leaves the item untouched. It does not cover a
path over 260 characters or the "Don't move files to the Recycle Bin" setting:
there Windows deletes without asking, so guard 2 is still needed.

## Evidence

Windows 11 (10.0.26300), inside Windows Sandbox (networking off), local NTFS,
Rust 1.99.0. 23 tests, all passing. To reproduce, with Windows Sandbox turned
on, run `spikes/s4-recycle-bin/run-in-sandbox.ps1`. Beside the tests it runs
`answer-dialogs.ps1`, which records every dialog Windows shows and answers it
as the running test asks ("No" by default). The tests refuse to run outside Sandbox.

### What works

| Case | Result |
|---|---|
| File deleted and restored | Back with the same content, creation and modification times |
| Three deletions of `report.txt`, restored in the order 2, 1, 3 | Each restore brought back the right content |
| Folder with a subfolder | Round-trips with its contents |
| Name with accents, Arabic script and Chinese | Round-trips |
| Hidden read-only file | Round-trips with the same attributes |
| Junction | The link goes to the bin; its target is untouched; restore brings back the link |
| Restore when a new file has taken the name | Refused (183). Both files untouched, the bin entry kept |
| Restore when the original folder is gone | Fails; the bin entry is kept |
| Restore after the bin entry was emptied | Fails; nothing is created |
| Restore of an entry that records a different origin | Refused |

### Where `IFileOperation` deletes the wrong thing or deletes permanently

"Unguarded" is a control test: the same code with both guards off. For the
size-limit rows it also leaves out `FOF_WANTNUKEWARNING`, to show the root
cause; for the others it keeps the flag, to show the flag does not help.

| Case | Unguarded | As designed |
|---|---|---|
| `a.` selected, `a` next to it | **Deletes `a`**, the wrong file, and reports success | Refused by guard 1; both untouched |
| Path over 260 characters | **Deleted permanently**, reported as success | Refused by guard 2; file untouched |
| "Don't move files to the Recycle Bin" on | **Deleted permanently** | Refused by guard 2; file untouched |
| File bigger than the bin's size limit | **Deleted permanently**, no prompt | Windows asks "This file is too big to recycle"; "No" keeps it, times intact |
| Folder bigger than the size limit | **Deleted permanently**, no prompt | Windows asks "This folder is too big to recycle"; "No" keeps it |
| Path with the `\\?\` prefix | Rejected by the shell (`E_INVALIDARG`) before any guard runs | Same |

"No" ends the operation with `0x80270000` (cancelled by the user). In the
probe the file prompt took several seconds to appear; the cause is not known.

What "Yes" does, tested:

| Item too big for the bin | Answer "Yes" |
|---|---|
| File | Deleted permanently. `PostDeleteItem` reports no Recycle Bin item |
| Folder | **Refused by guard 2** after the user said Yes. Windows deletes the folder's contents one item at a time, and `PreDeleteItem` is offered a file inside the folder, not the folder, without the recycle flag. Both files in the test folder are kept |

### What Microsoft documents, and what rests on tests alone

- [PreDeleteItem](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperationprogresssink-predeleteitem):
  an error return means "the delete operation and all subsequent operations
  pending … are canceled". Guards 1 and 2 rely on this.
- [PostDeleteItem](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperationprogresssink-postdeleteitem):
  `psiNewlyCreated` is the item "now in the Recycle Bin. If the item was fully
  deleted, this value is NULL." This is how we know the exact item.
- [SetOperationFlags](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-setoperationflags):
  `FOF_NOCONFIRMATION` and `FOF_WANTNUKEWARNING`, quoted above.
- [TRANSFER_SOURCE_FLAGS](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-_transfer_source_flags):
  `TSF_DELETE_RECYCLE_IF_POSSIBLE` is only "Recycle on file delete, if
  possible". That its absence in `PreDeleteItem` means a permanent delete, and
  which cases the nuke warning covers, rest on these tests alone.
- The `$I` file format (version 2) and the `$R`/`$I` naming are not documented.

## Requirements for M2

1. **Guard 1, same item.** In `PreDeleteItem`, refuse unless the item's
   file-system path is exactly the one the app asked for.
2. **Guard 2, no silent permanent delete.** In `PreDeleteItem`, refuse unless
   the flags include `TSF_DELETE_RECYCLE_IF_POSSIBLE`.
3. **Ask before a permanent delete.** Set `FOF_WANTNUKEWARNING`, and give the
   operation the app's main window with `SetOwnerWindow` (untested). "No":
   nothing changed. "Yes" on a file: `PostDeleteItem` reports no Recycle Bin
   item; record it as permanently deleted at the user's request, with no Undo.
   "Yes" on a folder: guard 2 refuses it, so the user would be asked again by
   requirement 5. M2 decides how to avoid asking twice without weakening
   guard 2, and tests it. Any such design must expect `PreDeleteItem` to name
   each item inside the folder, which guard 1's exact-path check refuses.
4. **An exception to ADR 0004.** The shell rejects `\\?\` paths, so the path
   handed to `IFileOperation` is the one ordinary path in `ops`; guard 1 makes
   that safe. Every other file call, including restore, uses verbatim paths.
5. If a guard refuses a delete, the UI offers permanent deletion as a
   separate, confirmed action, as Explorer does. It is never automatic.
6. **Undo** needs no shell call; the `$I` check stops it restoring a different
   item. If the move back succeeds and removing `$I` fails, that is a
   successful restore with a leftover to report, not a failure.
7. The progress sink is a heap-allocated COM object with a real reference
   count. The spike's sink lives on the stack with fake `AddRef`/`Release`;
   that did not crash in these tests, which proves nothing about the shell
   keeping its own reference.
8. Each row of the second table becomes a regression test on `ops`, run in
   Sandbox with the dialog answerer.

## Alternative considered

A first version kept `FOF_NOCONFIRMATION` and added a third guard: a temporary
hard link beside each file, moved back if Windows deleted the file
permanently. It worked in the same tests and never shows a Windows dialog, but
it relies on hard links (so trashing fails on FAT32 and exFAT drives), leaves a
`.steward-keep-*` file in the user's folder if the app crashes mid-delete, and
needs about 30 more lines. It was replaced by the documented flag. The cost of
that choice is one Windows dialog, rather than our own, for items too big for
the Recycle Bin.

## Not covered

- Other drives, USB and network drives (which may have no Recycle Bin),
  FAT32 and exFAT.
- OneDrive and other cloud placeholder files, which are often on Desktop and
  Documents.
- Files that already have several hard links; files open in another program,
  or a folder containing one.
- The prompt with an owner window.
- Several items in one operation: every test trashes one item at a time, and
  a guard's refusal cancels "all subsequent operations pending". M2 either
  runs one operation per item or tests a batch.
- An item restored by Explorer while our journal still holds it; Undo across
  a restart or sign-out; other users' bins.
- Whether Windows can return a differently capitalised path from the one we
  passed. If so, guard 1 and Undo would refuse valid requests (fail safe).
