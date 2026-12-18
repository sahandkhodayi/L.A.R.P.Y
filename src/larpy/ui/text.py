"""Sanitization helpers for untrusted text rendered in the terminal."""

from __future__ import annotations

import re

# C0/C1 control characters other than newline (0x0A) and tab (0x09), including
# ESC (0x1B), BEL (0x07), CSI (0x9B), and OSC (0x9D).
_CONTROL_CHARS_RE = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]")
# Bidirectional embedding/override/isolate controls can visually spoof text.
_BIDI_CONTROLS_RE = re.compile(r"[\u202a-\u202e\u2066-\u2069]")


def sanitize_terminal_text(text: str) -> str:
    """Remove terminal control sequences and bidi overrides from untrusted text.

    Newlines and tabs are preserved, and CRLF/CR line endings are normalized to LF.
    """
    normalized = text.replace("\r\n", "\n").replace("\r", "\n")
    cleaned = _CONTROL_CHARS_RE.sub("", normalized)
    return _BIDI_CONTROLS_RE.sub("", cleaned)
