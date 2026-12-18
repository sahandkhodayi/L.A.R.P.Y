"""Tests for terminal text sanitization."""

from __future__ import annotations

from larpy.ui.text import sanitize_terminal_text


def test_sanitize_strips_escape_sequences_and_control_characters() -> None:
    raw = "A\x1b[31mB\x07\x9b2J\x00\x08bid\u202eEVIL\u2066\x9d0;title\x07\tTAB\nLINE\r\nNEXT\rEND"

    cleaned = sanitize_terminal_text(raw)

    assert cleaned == "A[31mB2JbidEVIL0;title\tTAB\nLINE\nNEXT\nEND"
    for forbidden in ("\x1b", "\x07", "\x9b", "\x00", "\x08", "\u202e", "\u2066", "\x9d", "\r"):
        assert forbidden not in cleaned


def test_sanitize_preserves_plain_text_markdown_and_unicode() -> None:
    text = "Héllo 🌍\n```python\nprint('ok')\n```\n- **bold** `code`"
    assert sanitize_terminal_text(text) == text


def test_sanitize_handles_empty_string() -> None:
    assert sanitize_terminal_text("") == ""
