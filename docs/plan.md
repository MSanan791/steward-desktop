# Steward Desktop: plan (Windows first, macOS later)

Status: **draft for agreement.** Written under the Engineering Working Agreement.
This document is Trivial (prose only). The work it describes is High-risk (new
product, trash and data safety, installer and signing, secrets).

## 1. Decision and what it means

- **Now:** Windows only. One backend, one installer, one CI target.
- **Later:** macOS, as a second backend on the same code.
- **Linux:** not in this repo. The Ubuntu app stays upstream and untouched.

"Windows first" must not turn into "Windows only forever". Three rules keep
macOS cheap to add later, without writing any macOS code now (no dead code):

1. **All OS calls live in one `platform` module.** Everything else (plan, sort,
   tags, workspaces, search, markdown, the UI) sees only plain Rust types and
   `PathBuf`. No `#[cfg(windows)]` outside `platform`.
2. **Platform differences are capabilities, not assumptions.** Case-sensitivity,
   hidden-file rules, "what does Trash return", "where do tags live" are
   questions the module answers. Logic never hard-codes Windows behaviour
   (backslashes, drive letters, reserved names).
3. **The UI is Qt 6 / QML, which is already cross-platform.** Only chrome
   (window frame, tray, shortcuts) differs per OS and is isolated in one place.

When macOS starts, `platform` gets a second implementation and, only then, a
trait. A trait with one implementation today would be speculation.

## 2. Minimum OS and hardware (my choice, change if you disagree)

- **Windows 11, build 22621 (22H2) or later, x64.** Windows 10 reached end of
  support in October 2025, and each older version adds test cost for a shrinking
  audience. ARM64 later, once the x64 build is stable.
- **macOS (later): 13 or later**, Apple silicon and Intel. To be confirmed
  against the Qt version in use when that phase starts.
- Inference, not verified: the Qt 6 release chosen must support these OS
  versions. M0 checks it.

## 3. Stack (to be proved in M0, not assumed)

- Rust (edition 2024, toolchain pinned), Qt 6 + QML through cxx-qt, MSVC target.
- Files: `std::fs` plus the `notify` crate for watching (new dependency: needs
  your OK, §2.6).
- Windows specifics through the `windows` crate (Recycle Bin, Known Folders,
  registry, Credential Manager).
- Reuse from Steward for Ubuntu (a copy with the source commit recorded, only
  after §6 is settled): the QML, and the pure-logic modules (plan, sort,
  natural, pattern, tags, workspace, markdown, git, kind, MCP gate). Its
  `steward-core` cannot be a dependency: its manifest pulls in GLib and GIO.
- Not carried over: apt/snap/flatpak, bubblewrap, D-Bus, systemd, GNOME
  integrations, OneDrive FUSE client (Windows has OneDrive built in).

## 4. Phases

Each phase: design note, your agreement, branch, PR, CI green, review.

| # | Phase | Done when |
|---|---|---|
| M0 | Proofs of concept | cxx-qt + Qt hello window on MSVC; `MoveFileExW` never overwrites; Recycle Bin trash returns a restorable path; `notify` watches a folder; ADRs written |
| M1 | Skeleton | Workspace, pinned toolchain, `platform` module, fixture-home guard, Windows CI (build, clippy, test) |
| M2 | Engine | Listing, kinds, sort, `ops` (copy, move, rename, trash, undo journal) with tests on NTFS; long paths, UNC, reserved names, case-insensitive clashes |
| M3 | Browse | Window, sidebar (Known Folders, drives), tabs, views, path bar, live refresh |
| M4 | Tidy | Plan dialog, Tidy, Undo end to end |
| M5 | Search and index | Name search, index service, Peek, in-file search |
| M6 | Windows features | Free Up Space (Temp, caches, dev tools), Installed (registry, winget), About, Open In, tray, shortcut, autostart, Explorer drag-drop and clipboard |
| M7 | Test harness | UI Automation or app-state driver; portable scenarios kept portable |
| M8 | Release | Installer, code signing, winget manifest, privacy and docs |

macOS later: M-mac0 proofs (Qt on macOS, `renamex_np`, `trashItem`), then the
`platform` second implementation, notarized `.dmg`, macOS CI job.

## 5. Rules carried over from Steward for Ubuntu

Fixture-home guard (dev and test builds refuse a real profile), all file
changes through one `ops` module, a test with every task, no weakened tests,
nothing deleted outright (Recycle Bin), strings through gettext, accessible
names on every control. Dropped: "everything in Docker" (a native Windows build
cannot run in a Linux container).

## 6. Open decisions (need you)

Decided:
1. **Licence:** GPL-3.0-or-later (matches upstream; allows reusing its QML and
   logic with attribution).
2. **GitHub:** `MSanan791/steward-desktop`, public.
3. **Installer:** WiX-built MSI first, plus a winget manifest. MSIX or the
   Store later if wanted. **Code signing** through a signing service is a human
   step and a cost, needed before any public release.
4. **Name:** "Steward Desktop".

5. **`notify` crate** for folder watching: approved. Checked on crates.io on
   2026-12-15: 9.0.0 (stable), CC0-1.0 (compatible with GPL-3.0-or-later),
   needs Rust 1.91, last release 2026-11-21, about 73 million downloads in
   the last 90 days. M0 still proves its Windows behaviour (see
   [m0-design.md](m0-design.md)).

## 7. How the three apps relate

There are three apps and two codebases. The UI comes from Steward for Ubuntu
in all three; only the engine underneath differs.

| App | Codebase | Engine | UI |
|---|---|---|---|
| Ubuntu | `m-umair-khan-dev/steward` | `steward-core` (GLib/GIO) | the original QML |
| Windows | this repo | this repo's engine + the Windows `platform` | copied from Steward for Ubuntu |
| macOS (later) | this repo | the same engine + a macOS `platform` | the same copy as Windows |

macOS is not a third project: it shares this repo's QML, logic and `ops` with
Windows and adds only a second `platform` implementation (moves without
overwrite, Trash, known places, window chrome). It starts after M8.

The QML and logic are copies, so they drift from the Ubuntu app: a fix made on
one side reaches the other only when someone copies it again. Each copy records
its source commit so the two can be compared.

## 8. Not done

Nothing built or run. Every stack claim is an inference until M0 passes.
