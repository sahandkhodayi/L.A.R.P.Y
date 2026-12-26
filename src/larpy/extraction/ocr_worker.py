"""Run one Pix2Text OCR request in an isolated, killable process.

The parent process owns SQLite and UI state. This helper owns only the expensive
CPU model import, initialization, and image recognition. Its stdout is a single
JSON response; third-party progress/log output is redirected to stderr.
"""

from __future__ import annotations

import contextlib
import json
import os
import sys
import traceback
from collections.abc import Mapping
from typing import Any


def _jsonable(value: Any) -> Any:
    """Convert Pix2Text/numpy containers to JSON-safe Python values."""
    if isinstance(value, Mapping):
        return {str(key): _jsonable(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_jsonable(item) for item in value]
    if hasattr(value, "tolist"):
        try:
            return _jsonable(value.tolist())
        except Exception:
            pass
    if value is None or isinstance(value, (str, int, float, bool)):
        return value
    return str(value)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if len(args) != 1:
        print("Usage: python -m larpy.extraction.ocr_worker IMAGE_PATH", file=sys.stderr)
        return 2

    # Limit the number of CPU math threads on low-core machines. These variables
    # are set before torch is imported by Pix2Text.
    os.environ["OMP_NUM_THREADS"] = "2"
    os.environ["MKL_NUM_THREADS"] = "2"
    os.environ["OPENBLAS_NUM_THREADS"] = "2"
    os.environ["NUMEXPR_NUM_THREADS"] = "2"

    try:
        import importlib.util

        # Do not classify every ImportError as a missing Pix2Text package:
        # importing pix2text can fail because one of its own dependencies is
        # absent or incompatible. Preserve that distinction for the UI.
        if importlib.util.find_spec("pix2text") is None:
            print("Pix2Text package is not installed in this Python environment.", file=sys.stderr)
            return 10

        try:
            with contextlib.redirect_stdout(sys.stderr):
                from pix2text import Pix2Text  # type: ignore[import-not-found]
        except ModuleNotFoundError as exc:
            print(
                "Pix2Text is installed, but a runtime dependency is missing: "
                f"{exc.name or 'unknown module'} ({exc}).",
                file=sys.stderr,
            )
            traceback.print_exc(file=sys.stderr)
            return 11
        except ImportError as exc:
            print(
                f"Pix2Text is installed, but its imports failed: {type(exc).__name__}: {exc}",
                file=sys.stderr,
            )
            traceback.print_exc(file=sys.stderr)
            return 11

        with contextlib.redirect_stdout(sys.stderr):
            import torch  # type: ignore[import-not-found]

            torch.set_num_threads(2)
            engine = Pix2Text.from_config(
                enable_formula=True,
                enable_table=False,
                device="cpu",
            )
            result = engine.recognize(
                args[0],
                file_type="text_formula",
                return_text=False,
            )
        blocks = [result] if isinstance(result, Mapping) else result
        if not isinstance(blocks, list):
            raise TypeError("Pix2Text returned an unsupported result type.")
        sys.stdout.write(json.dumps(_jsonable(blocks), ensure_ascii=False))
        sys.stdout.flush()
        return 0
    except ModuleNotFoundError as exc:
        print(
            f"A local OCR runtime dependency is missing: {exc.name or 'unknown module'} ({exc}).",
            file=sys.stderr,
        )
        traceback.print_exc(file=sys.stderr)
        return 11
    except ImportError as exc:
        print(
            f"A local OCR runtime import failed: {type(exc).__name__}: {exc}",
            file=sys.stderr,
        )
        traceback.print_exc(file=sys.stderr)
        return 11
    except Exception as exc:  # noqa: BLE001 - report the subprocess failure to parent
        print(f"{type(exc).__name__}: {exc}", file=sys.stderr)
        traceback.print_exc(file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
