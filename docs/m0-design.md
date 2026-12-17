# M0: proofs of concept (design note)

Status: **draft for your agreement.** No code yet. Tier: High-risk (new
stack, trash and data safety, delivery). Written under the Engineering Working
Agreement §3 and §4: a POC comes before production code, and external behaviour
is checked against official sources and the pinned version.

## 1. Goal

Prove, with minimal reproductions, every assumption the plan
([plan.md](plan.md)) depends on, so M1 builds on evidence. Output: one small
throwaway crate per proof under `spikes/` (not part of the product workspace,
as in upstream Steward), one ADR per finding in `docs/adr/`, and a pass/fail
table here. If a proof fails, the ADR names the fallback and we re-agree the plan.

## 2. Proofs and pass criteria

| ID | Question | Pass when | Fallback if it fails |
|---|---|---|---|
| S1 | Do Rust, cxx-qt 0.10 and Qt 6 build and run a QML window on `x86_64-pc-windows-msvc`? | A QML window opens, a Rust `QObject` property updates a QML label, `cargo build --release` works from a clean checkout | Different Qt minor version; else re-open the UI stack decision |
| S2 | Which Qt 6 release supports Windows 11 22H2 and later, and is it licensed for GPL use? | Version and its support page recorded in the ADR from Qt's official documentation | Pick the nearest supported release |
| S3 | Does a move never overwrite on NTFS? | `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` fails with `ERROR_ALREADY_EXISTS` when the target exists, for a file and for a folder, and the source is untouched | Create-then-rename with a lock, documented |
| S4 | Can the Recycle Bin be written and restored with a known path? | `IFileOperation` trashes a file; the exact trashed item is identified afterwards (via `$Recycle.Bin` `$I`/`$R` files or the shell API); restoring puts it back, with its times, and never replaces an existing file | Own undo journal copies metadata; Undo uses shell restore by name |
| S5 | Does `notify` 9.0.0 report create, rename (old and new name), modify and delete on Windows? | A test folder produces the expected events within a timeout, including a rename pair, and a burst of 10,000 files does not lose the final state (overflow is detectable) | `notify` with a rescan on overflow; else a thin `ReadDirectoryChangesW` wrapper |
| S6 | Do long paths (over 260 characters), UNC paths, reserved names (`CON`, `NUL`), trailing dots and case-only renames behave as the engine will assume? | Each case listed in the ADR with the exact error code or result; Rust `std::fs` and the `windows` crate calls both tried | Normalise through `\\?\` paths in `platform` |
| S7 | Where do per-folder tags and folder styles live on Windows? | Alternate data streams written, read and removed on NTFS; behaviour on FAT32, exFAT and a network share recorded | A side table in the app database keyed by file ID |
| S8 | Known Folders, drives, hidden and system attributes, junctions and symlinks | Listed through the `windows` crate, results match Explorer for this machine | n/a (informational) |
| S9 | Does an unsigned MSI built with WiX install, start and uninstall cleanly? | Installed in a clean Windows 11 VM or Sandbox, uninstall leaves nothing behind | MSIX or Inno Setup, re-agreed |
| S10 | Does a GitHub Actions `windows-latest` job build S1 with a cache in an acceptable time? | Green run, time recorded | Larger runner or a pinned Qt cache |

## 3. What this needs on your machine (your go required)

Nothing is installed yet: `rustc`, `cargo`, MSVC Build Tools, Qt, CMake and WiX
were all not found on this machine (checked 2026-12-15, Windows 11 build
10.0.26300). These are installs on your computer, so I will not run them without
your yes:

- Rust through `rustup`, with the toolchain pinned in `rust-toolchain.toml`
  (`notify` 9 needs Rust 1.91 or later).
- Visual Studio Build Tools with the C++ workload (MSVC and the Windows SDK).
- Qt 6 for MSVC (version chosen in S2), via the official installer or `aqtinstall`.
- CMake and Ninja, if cxx-qt's build needs them (checked in S1).
- WiX Toolset (for S9 only, later in M0).
- A Windows 11 VM or Windows Sandbox for S4 and S9, so the real profile is never
  touched. All proofs run against a generated fixture folder, never your real files.

Estimated download and disk use will be stated before each install.

## 4. Order of work

1. S2, then S1 (the stack stands or falls here).
2. S3, S6, S8 (cheap, shape the engine).
3. S4, S5, S7 (the safety-critical ones).
4. S10, then S9.
5. A short summary table in this file, and an ADR per proof.

Each proof is its own branch and PR into this repo; the spikes are deleted or
archived once their ADR is written (nothing is left behind, §7). S4, S6 and S8
reuse S3's crate, so the spikes are archived together.

## 5. Out of scope

Any product code, any UI beyond the S1 hello window, macOS, signing, and any
change to Steward for Ubuntu.

## 6. Not run

Nothing in this note has been executed. The `notify` facts come from crates.io
metadata only; Windows behaviour (S5) is unproven until its spike passes.
