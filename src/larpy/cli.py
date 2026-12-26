"""Command-line entry point for L.A.R.P.Y."""

from __future__ import annotations

import argparse
import asyncio
import sys
from collections.abc import Sequence
from pathlib import Path

from larpy import __version__
from larpy.config import Settings, load_env_file
from larpy.conversation.service import ConversationService
from larpy.errors import LarpyError, StorageError
from larpy.providers import create_provider
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.app import LarpyApp


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="larpy",
        description="L.A.R.P.Y. — local desktop personal AI companion.",
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--desktop",
        action="store_true",
        help="Launch the native Qt desktop companion (the default).",
    )
    mode.add_argument(
        "--tui",
        action="store_true",
        help="Use the terminal (Textual) interface instead of the desktop window.",
    )
    return parser


async def _run(settings: Settings) -> int:
    store = SQLiteConversationStore(settings.db_path)
    try:
        provider = create_provider(settings)
        service = ConversationService(
            store=store,
            provider=provider,
            model=settings.model,
            system_prompt=settings.system_prompt,
        )
        try:
            app = LarpyApp(service)
            await app.run_async()
        finally:
            await service.aclose()
    finally:
        store.close()
    return 0


def _load_environment() -> None:
    load_env_file(Path.cwd() / ".env")
    load_env_file(Path.home() / ".larpy" / ".env")


def main(argv: Sequence[str] | None = None) -> int:
    """Run L.A.R.P.Y. and return a process exit code."""
    arguments = list(argv) if argv is not None else sys.argv[1:]
    if arguments[:1] == ["--larpy-region-selector"]:
        from larpy.capture.selector import main as selector_main

        return selector_main(arguments[1:])
    args = build_parser().parse_args(arguments)
    try:
        _load_environment()
        if args.tui:
            settings = Settings.from_env()
            return asyncio.run(_run(settings))

        # Import only for the desktop path, keeping the terminal fallback usable
        # on machines where the optional Qt package has not been installed.
        from larpy.ui.qt.app import run_from_environment

        forwarded = list(argv) if argv is not None else None
        return run_from_environment(forwarded)
    except ImportError as exc:
        print(
            "The native desktop UI requires PySide6 Essentials. "
            "Install the desktop dependencies with: python -m pip install -e .",
            file=sys.stderr,
        )
        print(str(exc), file=sys.stderr)
        return 1
    except StorageError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    except LarpyError as exc:
        print(f"Configuration error: {exc}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 130
