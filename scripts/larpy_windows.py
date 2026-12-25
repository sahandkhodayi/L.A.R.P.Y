"""PyInstaller entry point for the Windows desktop distribution."""

from __future__ import annotations

from larpy.ui.qt.app import main


if __name__ == "__main__":
    raise SystemExit(main())
