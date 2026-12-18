"""Tests for slash-command parsing."""

from __future__ import annotations

import pytest

from larpy.ui.commands import ChatInput, SlashCommand, parse_input


def test_plain_text_is_chat_input() -> None:
    assert parse_input("Hello there") == ChatInput(text="Hello there")


def test_whitespace_is_trimmed_for_chat_input() -> None:
    assert parse_input("  hello \n") == ChatInput(text="hello")


@pytest.mark.parametrize("raw", ["", "   ", "\t\n"])
def test_empty_input_returns_none(raw: str) -> None:
    assert parse_input(raw) is None


@pytest.mark.parametrize(
    ("raw", "name", "argument"),
    [
        ("/help", "help", ""),
        ("  /HELP  ", "help", ""),
        ("/help extra", "help", "extra"),
        ("/new", "new", ""),
        ("/clear", "clear", ""),
        ("/history", "history", ""),
        ("/history 42", "history", "42"),
        ("/history 42 extra", "history", "42 extra"),
        ("/model", "model", ""),
        (
            "/model deepseek/deepseek-v4.1-flash-1214-free",
            "model",
            "deepseek/deepseek-v4.1-flash-1214-free",
        ),
        ("/model   some-model  ", "model", "some-model"),
        ("/model\tother-model", "model", "other-model"),
        ("/exit", "exit", ""),
        ("/quit", "exit", ""),
        ("/QUIT", "exit", ""),
        ("/unknown arg", "unknown", "arg"),
        ("/", "", ""),
    ],
)
def test_slash_commands(raw: str, name: str, argument: str) -> None:
    assert parse_input(raw) == SlashCommand(name=name, argument=argument)


def test_slash_mid_text_is_chat_input() -> None:
    assert parse_input("what does /help do?") == ChatInput(text="what does /help do?")
