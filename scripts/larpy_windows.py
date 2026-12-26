"""PyInstaller entry point for the Windows desktop distribution."""

from __future__ import annotations

import sys

if sys.argv[1:2] == ["--larpy-region-selector"]:
    from larpy.capture.selector import main

    raise SystemExit(main(sys.argv[2:]))

from larpy.ui.qt.app import main

if __name__ == "__main__":
    raise SystemExit(main())
