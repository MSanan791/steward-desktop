# ADR 0002: cxx-qt 0.10 with Qt 6.12.1 on Windows

- **Status:** proposed
- **Date:** 2026-12-16
- **Task:** M0 S1 ([m0-design.md](../m0-design.md)); spike in `spikes/s1-qt-window/`

## Question

Do Rust, cxx-qt 0.10 and Qt 6.12.1 build and run a QML window on
`x86_64-pc-windows-msvc`? cxx-qt does not test against Qt 6.12 upstream.

## Result

**Yes. S1 passes**, with no patches to cxx-qt or Qt and no fallback needed. The
UI stack in the plan stands.

## Evidence

Environment: Windows 11 (10.0.26300), Rust 1.99.0, MSVC 14.44.35207, Windows SDK
10.0.26100.0, Qt 6.12.1 `msvc2022_64`, crate versions as in the spike's
`Cargo.lock`.

| Pass criterion | Observed |
|---|---|
| A QML window opens | Window "Steward S1 proof" opened from both the debug and the release build |
| A Rust `QObject` property updates a QML label | Button invoked through Windows UI Automation, label read back the same way. Debug: 0, 1, 2, 3. Release: three fresh runs of ten presses each, 1 to 10 in every run, unchanged while idle |
| `cargo build --release` works from a clean checkout | Fresh clone, `cargo build --release --locked`: exit 0 in 3 min 12 s. Debug build of the working tree: 3 min 33 s |

One earlier release run read 2 after a single scripted press. It did not
reproduce in the 30 presses above; the cause was not identified.

## To reproduce

From `spikes/s1-qt-window/`, in PowerShell:

```powershell
$env:QMAKE = 'C:\Qt\6.12.1\msvc2022_64\bin\qmake.exe'
$env:PATH = "C:\Qt\6.12.1\msvc2022_64\bin;$env:PATH"
cargo run --release
```

## Findings for later phases

- No CMake or Ninja was needed: Cargo, `QMAKE` and the MSVC Build Tools are
  enough.
- At run time the Qt `bin` directory must be on `PATH`. The installer (S9, M8)
  has to ship the Qt DLLs and QML modules.
- cxx-qt-build writes a `.qmlls.ini` containing absolute local paths next to
  `Cargo.toml`. It must be git-ignored in every crate that uses it.
- Qt Quick Controls were reachable through Windows UI Automation (find by name,
  invoke, read text) with no extra work. That is a good sign for the M7 test
  harness.

## Not covered

Running on a machine without Qt installed, debug-CRT distribution, HiDPI,
`QtQuick.Effects`, Multimedia and PDF, and CI (S10).
