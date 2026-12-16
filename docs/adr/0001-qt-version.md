# ADR 0001: Qt version for the Windows build

- **Status:** proposed
- **Date:** 2026-12-16
- **Task:** M0 S2 ([m0-design.md](../m0-design.md))

## Question

Which Qt 6 release supports our minimum OS (Windows 11 22H2, x64), and can a
GPL-3.0-or-later app use it?

## Decision

**Qt 6.12.1, MSVC 2022, x86_64, dynamically linked, used under the LGPLv3.**

This is conditional on S1: cxx-qt 0.10.0 is not tested upstream against Qt 6.12
(see below). If S1 fails on 6.12.1 for reasons specific to that release, the
fallback is **6.11.3**, then 6.10.1 (what cxx-qt tests), each re-recorded here.

## Evidence

Read on 2026-12-16.

| Finding | Source |
|---|---|
| Qt 6.12 supports Windows 11 x86_64 with MSVC 2022 and MSVC 2026. It is the last Qt version to support Windows 10 | [Supported Platforms, Qt 6.12](https://doc.qt.io/qt-6/supported-platforms.html) |
| Latest releases: 6.12.1 (standard support until 2031-09-30), 6.11.3 (until 2027-03-17). 6.10 standard support has ended | [Qt Releases](https://doc.qt.io/qt-6/qt-releases.html) |
| 6.12 is supported for five years, the LTS term. Only the initial patch releases of an LTS are immediately available to open-source users; later ones are commercial first | [Qt Releases](https://doc.qt.io/qt-6/qt-releases.html) |
| Qt Quick, Quick Controls, Quick Dialogs, SVG, Multimedia and PDF are each offered under LGPLv3 (or GPLv2) besides the commercial licence | Module pages: [Quick](https://doc.qt.io/qt-6/qtquick-index.html), [Controls](https://doc.qt.io/qt-6/qtquickcontrols-index.html), [Dialogs](https://doc.qt.io/qt-6/qtquickdialogs-index.html), [SVG](https://doc.qt.io/qt-6/qtsvg-index.html), [Multimedia](https://doc.qt.io/qt-6/qtmultimedia-index.html), [PDF](https://doc.qt.io/qt-6/qtpdf-index.html) (the PDF link redirected to Qt's snapshot docs) |
| Qt Multimedia bundles FFmpeg under LGPL-2.1-or-later plus permissive licences | [Multimedia](https://doc.qt.io/qt-6/qtmultimedia-index.html) |
| cxx-qt v0.10.0's CI runs on `windows-2022` with Qt 6.7.3 (MSVC 2019) and Qt 6.10.1 (MSVC 2022, debug build). No 6.11 or 6.12 entry was seen | [cxx-qt v0.10.0 test workflow](https://github.com/KDAB/cxx-qt/blob/v0.10.0/.github/workflows/github-cxx-qt-tests.yml) |
| The official online installer requires a Qt account | [Qt Online Installer](https://doc.qt.io/qt-6/qt-online-installation.html) |

## Inferences

- `QtQuick.Effects` and `QtQuick.Shapes` carry the Qt Quick licence. Their QML
  module pages had no licence text of their own; to be confirmed from the SBOM
  before the first release.
- "Windows 11" in Qt's table includes 22H2. The table names no build number.
  S1 and S9 test on a real Windows 11 system.

## Why 6.12.1

- It has support until 2031. 6.11 loses standard support three months from now.
- It officially supports our OS and compiler.
- MSVC 2022 rather than 2026, because it is the compiler cxx-qt tests.

## Consequences

- S1 carries the compatibility risk between cxx-qt 0.10.0 and Qt 6.12.1.
- Open-source users should not count on five years of 6.12 patches. Plan to
  move to later Qt minors for security fixes.
- Moving the minimum OS down to Windows 10 later would pin us to Qt 6.12 or older.
- M8 must meet the LGPLv3 distribution terms (replaceable Qt DLLs, licence
  texts) and ship third-party notices, including FFmpeg if Multimedia is used.
- Qt is installed with `aqtinstall` (owner's choice, 2026-12-16): a third-party
  downloader that needs no Qt account, pins the exact version, and is what
  cxx-qt's CI uses. The official installer would require a Qt account.
- aqtinstall 3.3.0 cannot install 6.12.1 as is: it requests
  `qt6_6121/qt6_6121/Updates.xml`, while Qt publishes this build under
  `qt6_6121/qt6_6121_msvc2022_64/`. Verified on 2026-12-16 that it installs
  (checksums on) when `aqt.archives.QtArchives._arch_ext` is overridden to
  return `"_msvc2022_64"` for the run. CI (S10) will need the same override
  until an aqtinstall release handles this layout.
