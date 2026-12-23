"""OpenAI-compatible chat-completions adapter with SSE streaming.

Only ``POST {base_url}/chat/completions`` is used. The adapter keeps all
gateway-specific parsing and error mapping inside this module so the rest of
the application sees provider-neutral events and errors.
"""

from __future__ import annotations

import json
import math
import re
from collections.abc import AsyncIterator, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from email.utils import parsedate_to_datetime
from typing import Any

import httpx

from larpy.config import validate_base_url
from larpy.errors import (
    ProviderAuthError,
    ProviderConnectionError,
    ProviderError,
    ProviderRateLimitError,
    ProviderResponseError,
)
from larpy.models import ChatMessage, StreamComplete, StreamEvent, TextDelta
from larpy.providers.base import ProviderCapabilities

_MAX_DETAIL_LENGTH = 300
_MAX_BODY_BYTES = 8192
_MAX_PROBE_CHARS = 4096
_BEARER_RE = re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+")


@dataclass(frozen=True, slots=True)
class _StreamChunk:
    text: str
    finish_reason: str | None


def _try_parse_json(text: str) -> Any:
    try:
        return json.loads(text)
    except (json.JSONDecodeError, TypeError, RecursionError):
        return None


def _error_message_from_payload(payload: Any) -> str | None:
    """Extract a human-readable error message from common API error shapes."""
    if not isinstance(payload, dict):
        return None
    error = payload.get("error")
    if isinstance(error, dict):
        for key in ("message", "detail", "code"):
            value = error.get(key)
            if isinstance(value, str) and value.strip():
                return value
    elif isinstance(error, str) and error.strip():
        return error
    for key in ("message", "detail"):
        value = payload.get(key)
        if isinstance(value, str) and value.strip():
            return value
    return None


def _parse_retry_after(value: str | None) -> float | None:
    """Parse a Retry-After header expressed as seconds or an HTTP date."""
    if not value:
        return None
    raw = value.strip()
    try:
        seconds = float(raw)
    except ValueError:
        try:
            retry_at = parsedate_to_datetime(raw)
        except (TypeError, ValueError, IndexError):
            return None
        if retry_at.tzinfo is None:
            retry_at = retry_at.replace(tzinfo=UTC)
        seconds = (retry_at - datetime.now(UTC)).total_seconds()
    if not math.isfinite(seconds):
        return None
    return max(0.0, seconds)


async def _iter_sse_data(response: httpx.Response, probe: list[str]) -> AsyncIterator[str]:
    """Yield ``data`` payloads from a server-sent-events response body.

    Until the first ``data:`` field appears, raw lines are collected into
    ``probe`` (bounded) so non-SSE error bodies can be reported usefully.
    """
    data_lines: list[str] = []
    saw_data = False
    probe_size = 0
    first_line = True
    async for line in response.aiter_lines():
        if first_line:
            first_line = False
            if line.startswith("\ufeff"):
                line = line[1:]
        if not saw_data and probe_size < _MAX_PROBE_CHARS:
            probe.append(line)
            probe_size += len(line) + 1
        if line == "":
            if data_lines:
                yield "\n".join(data_lines)
                data_lines.clear()
            continue
        if line.startswith(":"):
            # SSE comment / keep-alive.
            continue
        field, _, value = line.partition(":")
        if field != "data":
            # Ignore event:, id:, and retry: fields for chat-completion chunks.
            continue
        if not saw_data:
            saw_data = True
            probe.clear()
        if value.startswith(" "):
            value = value[1:]
        data_lines.append(value)
    if data_lines:
        yield "\n".join(data_lines)


class OpenAICompatibleProvider:
    """Streaming client for OpenAI-compatible ``/chat/completions`` endpoints."""

    def __init__(
        self,
        *,
        base_url: str,
        api_key: str,
        timeout: float = 60.0,
        transport: httpx.AsyncBaseTransport | None = None,
    ) -> None:
        self._base_url = validate_base_url(base_url)
        self._api_key = api_key
        self._capabilities = ProviderCapabilities(supports_streaming=True, supports_vision=False)
        self._client = httpx.AsyncClient(
            timeout=httpx.Timeout(timeout),
            transport=transport,
            follow_redirects=False,
            headers={
                "Authorization": f"Bearer {api_key}",
                "Accept": "text/event-stream",
            },
        )
        self._closed = False

    @property
    def name(self) -> str:
        return "openai_compatible"

    @property
    def capabilities(self) -> ProviderCapabilities:
        # The configured TokenRouter free route is text-only; do not imply vision.
        return self._capabilities

    async def stream_chat(
        self, messages: Sequence[ChatMessage], *, model: str
    ) -> AsyncIterator[StreamEvent]:
        payload = {
            "model": model,
            "messages": [message.to_wire() for message in messages],
            "stream": True,
        }
        url = f"{self._base_url}/chat/completions"
        received_text = False
        finish_reason: str | None = None
        saw_done = False
        probe: list[str] = []

        try:
            async with self._client.stream("POST", url, json=payload) as response:
                if not 200 <= response.status_code < 300:
                    body = await response.aread()
                    raise self._error_for_status(response, body)

                async for data in _iter_sse_data(response, probe):
                    if data.strip() == "[DONE]":
                        saw_done = True
                        break
                    chunk = self._parse_chunk(data)
                    if chunk.finish_reason is not None:
                        finish_reason = chunk.finish_reason
                    if chunk.text:
                        received_text = True
                        yield TextDelta(chunk.text)
        except httpx.TimeoutException as exc:
            raise ProviderConnectionError(
                "Timed out while waiting for the provider response. Please try again."
            ) from exc
        except httpx.DecodingError as exc:
            raise ProviderResponseError("Could not decode the provider response.") from exc
        except httpx.HTTPError as exc:
            raise ProviderConnectionError(
                "Network error while communicating with the provider. "
                "Check your connection and try again."
            ) from exc

        if not received_text:
            error_detail = self._stream_error_detail(probe)
            if error_detail is not None:
                raise ProviderResponseError(
                    f"Provider returned an error instead of an event stream: {error_detail}"
                )
            raise ProviderResponseError(
                "The provider returned an empty or non-streaming response. "
                "If you are using a reasoning model, try a higher output token limit."
            )
        if not saw_done and finish_reason is None:
            raise ProviderResponseError(
                "The provider stream ended before the response was complete."
            )
        yield StreamComplete(finish_reason=finish_reason)

    def _stream_error_detail(self, probe_lines: list[str]) -> str | None:
        text = "\n".join(probe_lines).strip()
        if not text:
            return None
        payload = _try_parse_json(text)
        detail = _error_message_from_payload(payload)
        return None if detail is None else self._sanitize_detail(detail)

    def _parse_chunk(self, data: str) -> _StreamChunk:
        parsed = _try_parse_json(data)
        if parsed is None:
            raise ProviderResponseError("Provider sent a malformed streaming response.")
        if not isinstance(parsed, dict):
            raise ProviderResponseError("Provider sent an unexpected streaming response.")
        if parsed.get("error"):
            detail = _error_message_from_payload(parsed)
            message = self._sanitize_detail(detail) if detail else "unknown error"
            raise ProviderResponseError(f"Provider reported an error during streaming: {message}")
        choices = parsed.get("choices")
        if not isinstance(choices, list):
            raise ProviderResponseError("Provider response is missing the 'choices' list.")
        if not choices:
            # Some providers send a final usage-only chunk with an empty choices list.
            return _StreamChunk(text="", finish_reason=None)
        choice = choices[0]
        if not isinstance(choice, dict):
            raise ProviderResponseError("Provider sent a malformed choice entry.")
        delta = choice.get("delta")
        if not isinstance(delta, dict):
            raise ProviderResponseError("Provider sent a non-streaming or malformed chunk.")
        content = delta.get("content")
        if content is None:
            text = ""
        elif isinstance(content, str):
            text = content
        else:
            raise ProviderResponseError("Provider sent message content in an unsupported format.")
        raw_finish = choice.get("finish_reason")
        if raw_finish is not None and not isinstance(raw_finish, str):
            raise ProviderResponseError("Provider sent an invalid finish reason.")
        finish_reason: str | None = None
        if isinstance(raw_finish, str) and raw_finish.strip():
            finish_reason = raw_finish.strip()
        return _StreamChunk(text=text, finish_reason=finish_reason)

    def _error_for_status(self, response: httpx.Response, body: bytes) -> ProviderError:
        status = response.status_code
        detail = self._detail_from_body(body)
        suffix = f" Provider detail: {detail}" if detail else ""
        if status in (401, 403):
            return ProviderAuthError(
                f"Authentication failed (HTTP {status}). Check LARPY_API_KEY and provider settings."
                f"{suffix}",
                status_code=status,
            )
        if status == 429:
            retry_after = _parse_retry_after(response.headers.get("retry-after"))
            wait = f" Retry after {retry_after:g} seconds." if retry_after is not None else ""
            return ProviderRateLimitError(
                f"Rate limit exceeded (HTTP 429).{wait}{suffix}",
                retry_after=retry_after,
            )
        if 300 <= status < 400:
            return ProviderResponseError(
                f"Provider returned an unexpected redirect (HTTP {status}). "
                f"Check LARPY_BASE_URL.{suffix}",
                status_code=status,
            )
        return ProviderResponseError(
            f"Provider request failed (HTTP {status}).{suffix}", status_code=status
        )

    def _detail_from_body(self, body: bytes) -> str:
        text = body[:_MAX_BODY_BYTES].decode("utf-8", errors="replace")
        payload = _try_parse_json(text)
        detail = _error_message_from_payload(payload)
        if detail is None:
            detail = text
        return self._sanitize_detail(detail)

    def _sanitize_detail(self, text: str) -> str:
        cleaned = text
        if self._api_key:
            cleaned = cleaned.replace(self._api_key, "[REDACTED]")
        cleaned = _BEARER_RE.sub("Bearer [REDACTED]", cleaned)
        cleaned = " ".join(cleaned.split())
        if len(cleaned) > _MAX_DETAIL_LENGTH:
            cleaned = cleaned[: _MAX_DETAIL_LENGTH - 1].rstrip() + "…"
        return cleaned

    async def aclose(self) -> None:
        if not self._closed:
            self._closed = True
            await self._client.aclose()
