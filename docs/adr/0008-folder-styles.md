# ADR 0008: Where a folder's style lives on Windows

- **Status:** accepted; the owner chose the database-only design on 2026-12-17
- **Date:** 2026-12-17
- **Task:** M0 S7 ([m0-design.md](../m0-design.md)); spike in `spikes/s7-folder-streams/`

## Question

Steward for Ubuntu keeps a folder's chosen symbol and colour on the folder, as
extended attributes, with a database fallback where those are missing. Can
Windows do the same with a named stream (an alternate data stream,
`folder:steward.style`), and how do FAT32, exFAT and a network share behave?

m0-design asks about "per-folder tags and folder styles". Only styles exist:
Steward for Ubuntu excludes Finder-style tags, so there are none to store.

## Result

**S7's pass criterion is met, but the streams lose on the facts.** A stream
on an NTFS folder can be written, read, replaced and removed. It survives a
rename, a move, and S4's Recycle Bin round trip. But it fails on exactly the
folders people are most likely to style:

1. **Read-only folders refuse it** with `ERROR_ACCESS_DENIED` (5). Explorer
   sets the read-only bit on every folder it customises: on this machine,
   Desktop, Documents, Downloads, Pictures, Music, Videos and OneDrive all have
   it. Clearing the bit would switch off the folder's `desktop.ini` (its own
   icon and name), so it is not an option.
2. **FAT32 and exFAT have no streams.** USB sticks and SD cards are usually
   one of these. The write fails cleanly, with `ERROR_INVALID_NAME` (123), and
   leaves nothing behind. The volume's flags say so before anything is tried.
3. **Writing a stream changes the folder's modified time,** so styling a
   folder would re-sort a view sorted by date. This one can be avoided, with
   one more Win32 call.

Since the fallback is needed for the most common folders anyway, the stream
would be an extra path, not the main one.

## Decision (accepted by the owner)

**Keep folder styles in the app database only. Write nothing to the user's
folders.** The planned fallback becomes the only store. Each row holds one of
three kinds of key, chosen per folder through a handle on the folder itself:

| Volume | Key | Tested |
|---|---|---|
| Local, file system named `NTFS` or `ReFS`, and `FileIdInfo` answers | `FILE_ID_INFO`: 64-bit volume serial plus 128-bit file ID | On NTFS: kept through rename, move within the volume, and S4's Recycle Bin round trip. ReFS by the docs only |
| Any other local file system, such as FAT32 and exFAT (which refuse `FileIdInfo` with `ERROR_INVALID_PARAMETER`, 87) | 32-bit serial from `GetVolumeInformationByHandleW`, plus the path without its drive (`GetFinalPathNameByHandleW`, `VOLUME_NAME_NONE`) | Both kept through a move; the path is the new one, as expected |
| Network share | The path with server and share (`VOLUME_NAME_NONE` gives `\server\share\...`) | On a loopback share. Why not the file ID: see below |

Why not use the file ID on shares: a loopback share passed NTFS's ID
through, but real servers are unknown. Samba also reports `NTFS` as its file
system by default, so the file system's name can't separate trustworthy
servers from the rest. How M1 tells a remote volume from a local one is not
tested here.

Every row also stores the folder's last known path, as Ubuntu's `folder_style`
table does.

Accepted limits:
- A style does not travel with a folder copied to another drive or machine, or
  into a backup.
- On path-keyed volumes (FAT, shares), a rename or move made outside the app
  loses the style. A new folder created at the old path then takes it on.
- A share reached under another name (`\\localhost`, `\\127.0.0.1`, a full
  domain name) has another key, so its styles seem to vanish. Inference, not
  tested.
- A local file system other than NTFS and ReFS is keyed by path even if it
  offers stable IDs. The allow-list is deliberate: a file system we have not
  tested gets the key that stays the same across a reboot or remount.
- A file ID reused by a new folder before the stale-row sweep (requirement 4)
  takes on the old style. Microsoft: "File IDs are not guaranteed to be unique
  over time", though on NTFS "a file keeps the same file ID until it is
  deleted".

It is only a style, not data, so these costs are small.

**Alternative:** use a stream where possible, as Ubuntu does with attributes,
and fall back to the database otherwise. The gain is that a style stays on
the folder itself, for any tool that copies a folder's streams; none was
tested. The costs:

- two stores and the rules between them, and writes to user folders (a
  high-risk area);
- the fallback still serves the most common folders;
- a style's location would depend on the folder's attributes, which Explorer
  can change at any time.

Not chosen. Had it been, M1 would have had to write with the time kept (requirement 6),
never clear the read-only bit, and copy the stream itself when `ops` copies a
folder. `create_dir` makes a folder without it.

## Evidence

Windows 11 (10.0.26300) and Windows Sandbox (diskpart 10.0.26100), Rust
1.99.0, no dependencies beyond the standard library. Win32 calls are declared
by hand, as in S3. The Recycle Bin step reuses S4's `trash` and `restore`.
Every query opens the item itself (`FILE_FLAG_OPEN_REPARSE_POINT`) and asks
through that handle, never through a root taken from the path string.

- On the host, `cargo test`: 6 passed, 4 ignored.
- In Sandbox, `run-in-sandbox.ps1`, which makes a FAT32 and an exFAT virtual
  disk and a loopback share at `\\localhost\s7`, then runs all tests: 10
  passed.
- Clippy is clean.

| Case | Result |
|---|---|
| NTFS: write, read, replace, remove a stream on a folder | All work. The stream is not a child of the folder and adds no entry to its parent. After removal, reading it gives `NotFound` |
| NTFS: rename, then move into another folder | Stream and 128-bit file ID kept |
| NTFS: S4's Recycle Bin and restore | Stream readable inside the bin; stream and 128-bit file ID kept after restore. Explorer's own Restore was not tried |
| NTFS: junction | Its own file ID and path, not its target's |
| NTFS: read-only folder | Write refused, `ERROR_ACCESS_DENIED` (5), also with the time-keeping write |
| NTFS: plain write | Folder's modified time changes |
| NTFS: write after `SetFileTime` with all bits set on the stream's handle | Time unchanged; the write still replaces the stream |
| NTFS: removing the stream | Time unchanged |
| FAT32 and exFAT | No `FILE_NAMED_STREAMS` flag; write fails with `ERROR_INVALID_NAME` (123), nothing created. `FileIdInfo` fails with `ERROR_INVALID_PARAMETER` (87). After a move, the 32-bit serial is the same and the drive-less path is the new one |
| Loopback SMB share on NTFS | Reports `NTFS` with `FILE_NAMED_STREAMS`; full round trip works; stream and 128-bit file ID kept by a move. `VOLUME_NAME_NONE` gives `\localhost\s7\...` |

The read-only attribute on the profile folders was read from this machine
(`Get-Item -Force`), not from a test, so as not to touch the real profile.

## Sources (Microsoft Learn, read 2026-12-17)

- [File Streams](https://learn.microsoft.com/en-us/windows/win32/fileio/file-streams):
  a stream's full name is "filename:stream name:stream type". The page does
  not say whether folders take named streams; the tests show NTFS folders do.
- [GetVolumeInformationByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationbyhandlew)
  and [GetVolumeInformationW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationw):
  `FILE_NAMED_STREAMS` means the volume "supports named streams". **Both pages
  list SMB 3.0 as "No"** ("SMB does not support volume management
  functions"). **This does not match what we saw:** on the loopback share the
  call worked and gave `NTFS`. M1 must not rely on it for shares.
- [SetFileTime](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setfiletime):
  a time with both halves set to 0xFFFFFFFF, passed right after opening,
  stops operations on that handle from changing that time.
- [FILE_ID_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info):
  a 64-bit volume serial and a 128-bit ID; together they "uniquely identify a
  file on a single computer". The page names no file systems. FAT's refusal
  comes from the tests.
- [BY_HANDLE_FILE_INFORMATION](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/ns-fileapi-by_handle_file_information):
  "File IDs are not guaranteed to be unique over time"; on NTFS "a file keeps
  the same file ID until it is deleted"; on FAT the ID comes from the entry's
  position, so it "can change over time"; the 64-bit ID "is not guaranteed to
  be unique on ReFS".
- [GetFinalPathNameByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew):
  `VOLUME_NAME_NONE` returns "the path with no drive information".
- [FILE_INFO_BY_HANDLE_CLASS](https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ne-minwinbase-file_info_by_handle_class):
  `FileIdExtdDirectoryInfo` lists a folder's entries with their 128-bit IDs.
- [OpenFileById](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-openfilebyid):
  needs "a handle to any file on a volume or share on which the file to be
  opened is stored", so it cannot answer for an unplugged drive, and it
  returns `ERROR_ACCESS_DENIED` for an item pending deletion (read by the
  reviewer agent).
- [File Attribute Constants](https://learn.microsoft.com/en-us/windows/win32/fileio/file-attribute-constants):
  `FILE_ATTRIBUTE_READONLY` "is not honored on directories". **This does not
  match what we saw:** NTFS refused a stream write on a read-only folder.
  Inference: the bit is ignored for the folder's contents (files can be added)
  but not for the folder's own data streams.
- [How to Customize Folders with Desktop.ini](https://learn.microsoft.com/en-us/windows/win32/shell/how-to-customize-folders-with-desktop-ini):
  `PathMakeSystemFolder` "sets the read-only bit on the folder" to turn on
  `desktop.ini` behaviour.
- Samba [smb.conf](https://www.samba.org/samba/docs/current/man-html/smb.conf.5.html),
  `fstype`: the default is NTFS "for compatibility with Windows NT" (read by
  the reviewer agent).

## Requirements for M1

1. Read everything about a folder (volume flags, serial, file ID, path)
   through a handle on the folder itself, opened with
   `FILE_FLAG_OPEN_REPARSE_POINT`, in `platform`. Never derive the volume from
   the path string: a mount point or junction would give the wrong volume.
   A junction keeps its own style.
2. Choose the key as in the table under "Decision": the file-ID key only for
   a local volume whose file system is named `NTFS` or `ReFS` and where
   `FileIdInfo` answers; the path key for everything else. Decide, and test,
   how `platform` tells a remote volume from a local one.
3. `ops` carries the style rows on every rename or move it makes that changes
   a key: the moved item's row and the row of every styled item beneath it.
   On a path-keyed volume that means rewriting the path prefix; for a move
   between volumes (copy then delete, ADR 0004) or between key kinds, it means
   re-keying each item.
4. Store the last known path with each row. Remove a row only when the volume
   with that row's serial is mounted and `OpenFileById` reports the ID as not
   found (M1 tests which error that is). Any other failure keeps the row: an
   unplugged drive, access denied, an item pending deletion. Do this in the
   background, never while a folder opens.
5. Listing must not open every subfolder to find its key. Read IDs in bulk
   while listing (`FileIdExtdDirectoryInfo`), or look styles up in the
   background. Not measured.
6. Not needed now that streams were not chosen; kept for any later change.
   To write a stream: open it, call `SetFileTime` with all
   bits set for the last-write time, then truncate and write. Never clear a
   folder's read-only bit, and treat `ERROR_ACCESS_DENIED` and
   `ERROR_INVALID_NAME` as "use the database".

## Not covered

- ReFS and Dev Drive: no volume of either was made. The key rule there rests
  on Microsoft's documentation.
- Real network servers (Samba, NAS devices) and shares backed by FAT or exFAT.
  Only a loopback share on NTFS was tested.
- Mount points: this machine has one volume. The handle-based calls avoid the
  path-string mistake by design, but a FAT volume mounted in a folder was not
  tried.
- OneDrive placeholders, and folders the user has no write access to (the
  Sandbox user is an administrator).
- Whether a stream write sends a change event to a watch on the parent folder
  (S5's watcher), and what Explorer, robocopy, zip or git do with a folder's
  stream when they copy it.
- The cost of finding keys while listing a large folder.
- Volume serial numbers that collide, for example on cloned disks. Not seen;
  an inference from how serials are made.
