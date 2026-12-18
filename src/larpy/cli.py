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
        description="L.A.R.P.Y. — local terminal personal AI system assistant.",
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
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
    build_parser().parse_args(argv)
    try:
        load_env_file(Path.cwd() / ".env")
        settings = Settings.from_env()
    except LarpyError as exc:
        print(f"Configuration error: {exc}", file=sys.stderr)
        return 2
    try:
        return asyncio.run(_run(settings))
    except LarpyError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 130
