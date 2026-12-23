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
from larpy.errors import LarpyError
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
        help="Explicitly launch the desktop window.",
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


def main(argv: Sequence[str] | None = None) -> int:
    """Run L.A.R.P.Y. and return a process exit code."""
    args = build_parser().parse_args(argv)
    try:
        load_env_file(Path.cwd() / ".env")
        settings = Settings.from_env()
    except LarpyError as exc:
        print(f"Configuration error: {exc}", file=sys.stderr)
        return 2
    try:
        if args.tui:
            return asyncio.run(_run(settings))
        from larpy.ui.desktop.platform_support import probe_desktop_environment
        from larpy.ui.desktop.shell import run_desktop

        environment = probe_desktop_environment()
        if not environment.available:
            print(f"Desktop UI unavailable: {environment.reason}", file=sys.stderr)
            print(environment.install_hint, file=sys.stderr)
            print(
                "Run `larpy --tui` to use the terminal interface in this environment.",
                file=sys.stderr,
            )
            return 1
        return run_desktop(settings, environment=environment)
    except LarpyError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
