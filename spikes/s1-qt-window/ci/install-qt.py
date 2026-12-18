"""Install Qt 6.12.1 for MSVC into C:\\Qt with aqtinstall 3.3.0 (ADR 0001).

aqtinstall 3.3.0 asks for qt6_6121/qt6_6121/Updates.xml, but Qt publishes
this build under qt6_6121/qt6_6121_msvc2022_64/. Overriding the folder suffix
for this run is enough; checksums stay on. Drop this once aqtinstall handles it.
"""
import sys

import aqt
from aqt.archives import QtArchives

QtArchives._arch_ext = lambda self: "_msvc2022_64"

if __name__ == "__main__":
    sys.argv = [
        "aqt", "install-qt", "windows", "desktop", "6.12.1", "win64_msvc2022_64",
        "--outputdir", r"C:\Qt",
    ]
    sys.exit(aqt.main())
