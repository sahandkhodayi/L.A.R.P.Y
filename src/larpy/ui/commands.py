"""Slash-command parsing for the terminal interface."""

from __future__ import annotations

from dataclasses import dataclass

HELP_TEXT = """\
Available commands:
  /help              Show this help
  /new               Start a new conversation (the current one stays in history)
  /clear             Delete the current conversation and clear the screen
  /history [id]      List recent conversations, or load one by its id
  /model [model_id]  Show the active model, or switch models for this session
  /exit              Quit L.A.R.P.Y. (alias: /quit)

Type a message and press Enter to chat. Press Esc to cancel a streaming reply.\
"""


@dataclass(frozen=True, slots=True)
class ChatInput:
    """Regular text to send to the model."""

    text: str


@dataclass(frozen=True, slots=True)
class SlashCommand:
    """A command typed by the user; unknown names are preserved for reporting."""

    name: str
    argument: str = ""


ParsedInput = ChatInput | SlashCommand


def parse_input(raw: str) -> ParsedInput | None:
    """Parse raw input into a chat message or slash command.

    Returns ``None`` for empty or whitespace-only input.
    """
    text = raw.strip()
    if not text:
        return None
    if not text.startswith("/"):
        return ChatInput(text)
    parts = text[1:].split(None, 1)
    if not parts:
        return SlashCommand(name="")
    name = parts[0].lower()
    if name == "quit":
        name = "exit"
    argument = parts[1].strip() if len(parts) > 1 else ""
    return SlashCommand(name=name, argument=argument)
