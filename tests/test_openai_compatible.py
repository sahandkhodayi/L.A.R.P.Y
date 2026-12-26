"""Tests for the OpenAI-compatible streaming provider adapter (mocked HTTP)."""

from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator, Callable, Sequence
from typing import Any

import httpx
import pytest

from larpy.config import Settings
from larpy.errors import (
    ConfigError,
    ProviderAuthError,
    ProviderConnectionError,
    ProviderError,
    ProviderRateLimitError,
    ProviderResponseError,
)
from larpy.models import (
    ChatMessage,
    ConnectionTestResult,
    Role,
    StreamComplete,
    StreamEvent,
    TextDelta,
)
from larpy.providers import create_provider
from larpy.providers.openai_compatible import OpenAICompatibleProvider

SSE_HEADERS = {"content-type": "text/event-stream; charset=utf-8"}
API_KEY = "test-secret-key-123"
MODEL = "deepseek/deepseek-v4.1-flash-1214-free"


def payload_json(
    content: str | None = None,
    *,
    finish_reason: str | None = None,
    role: str | None = None,
) -> str:
    delta: dict[str, Any] = {}
    if role is not None:
        delta["role"] = role
    if content is not None:
        delta["content"] = content
    payload = {
        "id": "chatcmpl-test",
        "object": "chat.completion.chunk",
        "choices": [{"index": 0, "delta": delta, "finish_reason": finish_reason}],
    }
    return json.dumps(payload, ensure_ascii=False)


def chunk_event(
    content: str | None = None,
    *,
    finish_reason: str | None = None,
    role: str | None = None,
) -> str:
    return f"data: {payload_json(content, finish_reason=finish_reason, role=role)}\n\n"


DONE = "data: [DONE]\n\n"


class ChunkStream(httpx.AsyncByteStream):
    """Async byte stream with optional gate or failure to simulate network behavior."""

    def __init__(
        self,
        chunks: Sequence[bytes],
        *,
        error_after: BaseException | None = None,
        gate: asyncio.Event | None = None,
        started: asyncio.Event | None = None,
    ) -> None:
        self._chunks = list(chunks)
        self._error_after = error_after
        self._gate = gate
        self._started = started
        self.closed = False

    async def __aiter__(self) -> AsyncIterator[bytes]:
        if self._started is not None:
            self._started.set()
        for chunk in self._chunks:
            yield chunk
        if self._error_after is not None:
            raise self._error_after
        if self._gate is not None:
            await self._gate.wait()

    async def aclose(self) -> None:
        self.closed = True


def make_provider(
    handler: Callable[[httpx.Request], httpx.Response],
    *,
    base_url: str = "https://api.tokenrouter.com/v1",
    api_key: str = API_KEY,
) -> OpenAICompatibleProvider:
    return OpenAICompatibleProvider(
        base_url=base_url,
        api_key=api_key,
        timeout=5.0,
        transport=httpx.MockTransport(handler),
    )


def content_provider(
    body: str | bytes,
    *,
    status: int = 200,
    headers: dict[str, str] | None = None,
    api_key: str = API_KEY,
) -> OpenAICompatibleProvider:
    payload = body.encode("utf-8") if isinstance(body, str) else body

    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(
            status, headers=headers or SSE_HEADERS, content=payload, request=request
        )

    return make_provider(handler, api_key=api_key)


def stream_provider(stream: ChunkStream) -> OpenAICompatibleProvider:
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(200, headers=SSE_HEADERS, stream=stream, request=request)

    return make_provider(handler)


def status_provider(
    status: int,
    body: str = "",
    headers: dict[str, str] | None = None,
    *,
    api_key: str = API_KEY,
) -> tuple[OpenAICompatibleProvider, list[httpx.Request]]:
    captured: list[httpx.Request] = []

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(status, headers=headers or {}, content=body.encode("utf-8"))

    return make_provider(handler, api_key=api_key), captured


async def collect_events(
    provider: OpenAICompatibleProvider,
    *,
    messages: Sequence[ChatMessage] | None = None,
    model: str = MODEL,
) -> list[StreamEvent]:
    request_messages = list(messages) if messages is not None else [ChatMessage(Role.USER, "Hello")]
    try:
        return [event async for event in provider.stream_chat(request_messages, model=model)]
    finally:
        await provider.aclose()


async def stream_error(
    provider: OpenAICompatibleProvider,
    *,
    messages: Sequence[ChatMessage] | None = None,
    model: str = MODEL,
) -> tuple[list[StreamEvent], ProviderError]:
    request_messages = list(messages) if messages is not None else [ChatMessage(Role.USER, "Hello")]
    events: list[StreamEvent] = []
    try:
        with pytest.raises(ProviderError) as excinfo:
            async for event in provider.stream_chat(request_messages, model=model):
                events.append(event)
        return events, excinfo.value
    finally:
        await provider.aclose()


def test_provider_rejects_plain_http_remote_base_url() -> None:
    with pytest.raises(ConfigError) as excinfo:
        OpenAICompatibleProvider(
            base_url="http://api.tokenrouter.com/v1",
            api_key=API_KEY,
            transport=httpx.MockTransport(lambda request: httpx.Response(500)),
        )
    message = str(excinfo.value)
    assert "https://" in message
    assert API_KEY not in message


async def test_streams_text_and_sends_openai_compatible_request() -> None:
    captured: list[httpx.Request] = []
    body = (
        chunk_event(role="assistant", content="")
        + chunk_event("Hel")
        + chunk_event("lo")
        + chunk_event(finish_reason="stop")
        + 'data: {"choices": [], "usage": {"prompt_tokens": 1, "completion_tokens": 2}}\n\n'
        + DONE
    )

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200, headers=SSE_HEADERS, content=body.encode("utf-8"), request=request
        )

    provider = make_provider(handler, base_url="https://api.tokenrouter.com/v1/")
    assert provider.name == "openai_compatible"
    assert provider.capabilities.supports_streaming is True
    assert provider.capabilities.supports_vision is False

    messages = [ChatMessage(Role.SYSTEM, "Be brief."), ChatMessage(Role.USER, "Hi")]
    events = await collect_events(provider, messages=messages, model="some/model")

    assert events == [
        TextDelta("Hel"),
        TextDelta("lo"),
        StreamComplete(finish_reason="stop"),
    ]
    assert len(captured) == 1
    request = captured[0]
    assert request.method == "POST"
    assert str(request.url) == "https://api.tokenrouter.com/v1/chat/completions"
    assert request.headers["authorization"] == f"Bearer {API_KEY}"
    assert request.headers["accept"] == "text/event-stream"
    assert request.headers["content-type"] == "application/json"
    assert json.loads(request.content) == {
        "model": "some/model",
        "messages": [
            {"role": "system", "content": "Be brief."},
            {"role": "user", "content": "Hi"},
        ],
        "stream": True,
    }


async def test_local_http_base_url_is_supported() -> None:
    captured: list[httpx.Request] = []

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200,
            headers=SSE_HEADERS,
            content=(chunk_event("ok") + DONE).encode("utf-8"),
            request=request,
        )

    provider = make_provider(handler, base_url="http://localhost:11434/v1///")
    events = await collect_events(provider)
    assert events == [TextDelta("ok"), StreamComplete(finish_reason=None)]
    assert str(captured[0].url) == "http://localhost:11434/v1/chat/completions"


async def test_utf8_bom_at_start_of_stream_is_ignored() -> None:
    body = "\ufeff" + chunk_event(role="assistant", content="ok") + DONE
    provider = content_provider(body.encode("utf-8"))
    events = await collect_events(provider)
    assert events == [TextDelta("ok"), StreamComplete(finish_reason=None)]


async def test_done_sentinel_tolerates_surrounding_whitespace() -> None:
    provider = content_provider(chunk_event("ok") + "data:  [DONE]  \n\n")
    events = await collect_events(provider)
    assert events == [TextDelta("ok"), StreamComplete(finish_reason=None)]


async def test_handles_byte_splits_crlf_comments_and_unicode() -> None:
    raw = (
        ": keep-alive\r\n\r\n"
        "event: message\r\n"
        "id: 1\r\n"
        f"data: {payload_json('Héllo 🌍', role='assistant')}\r\n\r\n"
        f"data: {payload_json('!')}\r\n\r\n"
        f"data: {payload_json(finish_reason='stop')}\r\n\r\n"
        "data: [DONE]\r\n\r\n"
    ).encode()
    pieces = [raw[index : index + 5] for index in range(0, len(raw), 5)]
    provider = stream_provider(ChunkStream(pieces))

    events = await collect_events(provider)

    assert events == [
        TextDelta("Héllo 🌍"),
        TextDelta("!"),
        StreamComplete(finish_reason="stop"),
    ]


async def test_multiline_data_event_and_done_without_finish_reason() -> None:
    body = (
        'data: {"choices":\ndata: [{"delta": {"content": "ok"}, "finish_reason": null}]}\n\n' + DONE
    )
    provider = content_provider(body)
    events = await collect_events(provider)
    assert events == [TextDelta("ok"), StreamComplete(finish_reason=None)]


async def test_data_field_without_space_is_accepted() -> None:
    body = f"data:{payload_json('ok')}\n\n" + DONE
    provider = content_provider(body)
    events = await collect_events(provider)
    assert events == [TextDelta("ok"), StreamComplete(finish_reason=None)]


async def test_finish_reason_ends_stream_even_without_done_sentinel() -> None:
    body = chunk_event("Hi") + chunk_event(finish_reason="length")
    provider = content_provider(body)
    events = await collect_events(provider)
    assert events == [TextDelta("Hi"), StreamComplete(finish_reason="length")]


async def test_stream_ending_without_done_or_finish_reason_is_incomplete() -> None:
    provider = content_provider(chunk_event("partial"))
    events, error = await stream_error(provider)
    assert events == [TextDelta("partial")]
    assert isinstance(error, ProviderResponseError)
    assert "ended before" in str(error)


@pytest.mark.parametrize(
    "body",
    [
        "",
        DONE,
        chunk_event(role="assistant", content="") + DONE,
        chunk_event(finish_reason="stop") + DONE,
    ],
)
async def test_empty_stream_is_reported_as_response_error(body: str) -> None:
    provider = content_provider(body)
    events, error = await stream_error(provider)
    assert events == []
    assert isinstance(error, ProviderResponseError)
    assert "empty or non-streaming" in str(error)


@pytest.mark.parametrize(
    ("status", "body"),
    [
        (400, '{"error": {"message": "bad request"}}'),
        (404, ""),
        (422, '{"detail": "invalid model"}'),
        (500, '{"error": {"message": "server exploded"}}'),
        (503, "<html><body>Service Unavailable</body></html>"),
    ],
)
async def test_other_error_statuses_raise_response_error(status: int, body: str) -> None:
    provider, _ = status_provider(status, body)
    events, error = await stream_error(provider)
    assert events == []
    assert type(error) is ProviderResponseError
    assert error.status_code == status
    assert f"HTTP {status}" in str(error)


@pytest.mark.parametrize("status", [401, 403])
async def test_auth_failures_raise_auth_error(status: int) -> None:
    provider, _ = status_provider(status, '{"error": {"message": "Invalid credentials"}}')
    _, error = await stream_error(provider)
    assert isinstance(error, ProviderAuthError)
    assert error.status_code == status
    message = str(error)
    assert f"HTTP {status}" in message
    assert "LARPY_API_KEY" in message
    assert "Invalid credentials" in message


async def test_rate_limit_parses_retry_after_seconds() -> None:
    provider, _ = status_provider(
        429,
        '{"error": {"message": "slow down"}}',
        headers={"retry-after": "2.5"},
    )
    _, error = await stream_error(provider)
    assert isinstance(error, ProviderRateLimitError)
    assert error.retry_after == 2.5
    assert "Retry after 2.5 seconds" in str(error)
    assert "slow down" in str(error)


async def test_rate_limit_parses_http_date_retry_after() -> None:
    provider, _ = status_provider(429, headers={"retry-after": "Wed, 21 Oct 2015 07:28:00 GMT"})
    _, error = await stream_error(provider)
    assert isinstance(error, ProviderRateLimitError)
    assert error.retry_after == 0.0
    assert "Retry after" in str(error)


@pytest.mark.parametrize("header", [None, "soon", "-1", "nan"])
async def test_rate_limit_tolerates_missing_or_invalid_retry_after(header: str | None) -> None:
    headers = {} if header is None else {"retry-after": header}
    provider, _ = status_provider(429, headers=headers)
    _, error = await stream_error(provider)
    assert isinstance(error, ProviderRateLimitError)
    if header in (None, "soon"):
        assert error.retry_after is None
        assert "Retry after" not in str(error)
    elif header == "-1":
        assert error.retry_after == 0.0
    else:
        assert error.retry_after is None


async def test_redirect_is_reported_with_configuration_hint() -> None:
    provider, _ = status_provider(302, headers={"location": "https://elsewhere.example/v1"})
    _, error = await stream_error(provider)
    assert type(error) is ProviderResponseError
    assert error.status_code == 302
    assert "redirect" in str(error)
    assert "LARPY_BASE_URL" in str(error)


async def test_error_detail_redacts_api_key_and_bearer_tokens() -> None:
    body = json.dumps(
        {
            "error": {
                "message": (
                    f"Incorrect API key provided: {API_KEY}. "
                    "Authorization: Bearer another-token-456"
                )
            }
        }
    )
    provider, _ = status_provider(401, body)
    _, error = await stream_error(provider)
    message = str(error)
    assert API_KEY not in message
    assert "another-token-456" not in message
    assert "[REDACTED]" in message
    assert "Bearer [REDACTED]" in message
    assert API_KEY not in repr(error)


async def test_error_detail_is_bounded_and_single_line() -> None:
    long_message = "word " * 500
    provider, _ = status_provider(500, json.dumps({"error": {"message": long_message}}))
    _, error = await stream_error(provider)
    message = str(error)
    assert "\n" not in message
    detail = message.split("Provider detail: ", 1)[1]
    assert len(detail) <= 300
    assert detail.endswith("…")


async def test_non_json_error_body_is_sanitized() -> None:
    provider, _ = status_provider(
        502, "<html>\n  <body>Bad Gateway " + API_KEY + "</body>\n</html>"
    )
    _, error = await stream_error(provider)
    message = str(error)
    assert API_KEY not in message
    assert "[REDACTED]" in message
    assert "\n" not in message


async def test_connect_error_becomes_connection_error() -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        raise httpx.ConnectError("connection refused", request=request)

    provider = make_provider(handler)
    events, error = await stream_error(provider)
    assert events == []
    assert isinstance(error, ProviderConnectionError)
    assert error.status_code is None
    assert "Network error" in str(error)
    assert API_KEY not in str(error)


async def test_reasoning_content_chunks_are_ignored_until_content_arrives() -> None:
    body = (
        'data: {"choices":[{"delta":{"role":"assistant",'
        '"reasoning_content":"think"},"finish_reason":null}]}\n\n'
        + chunk_event("42")
        + chunk_event(finish_reason="stop")
        + DONE
    )
    provider = content_provider(body)
    events = await collect_events(provider)
    assert events == [TextDelta("42"), StreamComplete(finish_reason="stop")]


async def test_cancelling_consumer_closes_upstream_stream() -> None:
    stream = ChunkStream(
        [chunk_event("first").encode("utf-8")],
        gate=asyncio.Event(),
    )
    provider = stream_provider(stream)
    messages = [ChatMessage(Role.USER, "Hello")]

    async def consume() -> None:
        async for _event in provider.stream_chat(messages, model=MODEL):
            pass

    task = asyncio.create_task(consume())
    await asyncio.sleep(0.05)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    await provider.aclose()
    assert stream.closed


async def test_test_connection_sends_real_non_streaming_completion() -> None:
    captured: list[httpx.Request] = []

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200,
            json={
                "model": "deepseek-v4.1-flash-1214",
                "choices": [{"message": {"content": "L.A.R.P.Y. online"}}],
            },
        )

    provider = make_provider(handler)
    try:
        result = await provider.test_connection(model=MODEL)
    finally:
        await provider.aclose()
    assert isinstance(result, ConnectionTestResult)
    assert result.model == "deepseek-v4.1-flash-1214"
    assert result.reply == "L.A.R.P.Y. online"
    assert result.latency_ms >= 0
    request = captured[0]
    assert str(request.url) == "https://api.tokenrouter.com/v1/chat/completions"
    assert request.headers["authorization"] == f"Bearer {API_KEY}"
    assert request.headers["accept"] == "application/json"
    body = json.loads(request.content)
    assert body["stream"] is False
    assert body["model"] == MODEL
    assert body["max_tokens"] >= 64


async def test_test_connection_redacts_key_echoed_in_reply() -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(
            200,
            json={
                "model": MODEL,
                "choices": [{"message": {"content": f"echo {API_KEY} done"}}],
            },
        )

    provider = make_provider(handler)
    try:
        result = await provider.test_connection(model=MODEL)
    finally:
        await provider.aclose()
    assert API_KEY not in result.reply
    assert "[REDACTED]" in result.reply


async def test_test_connection_maps_auth_empty_and_invalid_errors() -> None:
    for status, body, expected in [
        (401, json.dumps({"error": {"message": f"bad key {API_KEY}"}}), ProviderAuthError),
        (429, '{"error":{"message":"slow down"}}', ProviderRateLimitError),
        (500, "provider exploded", ProviderResponseError),
        (200, json.dumps({"choices": [{"message": {"content": ""}}]}), ProviderResponseError),
        (200, "not json", ProviderResponseError),
    ]:
        provider, _ = status_provider(status, body)
        try:
            with pytest.raises(expected) as excinfo:
                await provider.test_connection(model=MODEL)
            assert API_KEY not in str(excinfo.value)
        finally:
            await provider.aclose()


async def test_list_models_discovers_unique_ids_and_maps_errors() -> None:
    captured: list[httpx.Request] = []

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200,
            json={
                "data": [
                    {"id": "provider/model-b"},
                    {"id": "provider/model-a"},
                    {"id": "provider/model-b"},
                    {"id": 123},
                    {"id": ""},
                ]
            },
        )

    provider = make_provider(handler)
    try:
        models = await provider.list_models()
    finally:
        await provider.aclose()
    assert models == ["provider/model-b", "provider/model-a"]
    assert str(captured[0].url) == "https://api.tokenrouter.com/v1/models"
    assert captured[0].headers["authorization"] == f"Bearer {API_KEY}"

    provider, _ = status_provider(401, '{"error":{"message":"Invalid credentials"}}')
    try:
        with pytest.raises(ProviderAuthError):
            await provider.list_models()
    finally:
        await provider.aclose()

    provider, _ = status_provider(200, '{"data": []}')
    try:
        with pytest.raises(ProviderResponseError, match="no model ids"):
            await provider.list_models()
    finally:
        await provider.aclose()

    provider, _ = status_provider(200, "not json")
    try:
        with pytest.raises(ProviderResponseError, match="invalid model list"):
            await provider.list_models()
    finally:
        await provider.aclose()


async def test_test_connection_network_errors_are_safe() -> None:
    def timeout(request: httpx.Request) -> httpx.Response:
        raise httpx.ConnectTimeout("timed out", request=request)

    provider = make_provider(timeout)
    try:
        with pytest.raises(ProviderConnectionError, match="(?i)timed out"):
            await provider.test_connection(model=MODEL)
    finally:
        await provider.aclose()

    provider = make_provider(timeout)
    try:
        with pytest.raises(ProviderConnectionError, match="(?i)timed out"):
            await provider.list_models()
    finally:
        await provider.aclose()


async def test_timeout_becomes_connection_error() -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        raise httpx.ReadTimeout("timed out", request=request)

    provider = make_provider(handler)
    _, error = await stream_error(provider)
    assert isinstance(error, ProviderConnectionError)
    assert "Timed out" in str(error)


async def test_connection_drop_mid_stream_keeps_partial_text_and_raises() -> None:
    stream = ChunkStream(
        [chunk_event("partial").encode("utf-8")],
        error_after=httpx.ReadError("connection reset"),
    )
    provider = stream_provider(stream)
    events, error = await stream_error(provider)
    assert events == [TextDelta("partial")]
    assert isinstance(error, ProviderConnectionError)
    assert stream.closed


@pytest.mark.parametrize(
    ("body", "expected_fragment"),
    [
        ("data: not-json\n\n", "malformed"),
        ("data: [1, 2]\n\n", "unexpected"),
        ('data: {"foo": 1}\n\n', "choices"),
        ('data: {"choices": "nope"}\n\n', "choices"),
        ('data: {"choices": [42]}\n\n', "choice"),
        ('data: {"choices": [{"message": {"content": "hi"}}]}\n\n', "malformed"),
        ('data: {"choices": [{"delta": {"content": 123}}]}\n\n', "unsupported"),
        (
            'data: {"choices": [{"delta": {"content": [{"type": "text", "text": "hi"}]}}]}\n\n',
            "unsupported",
        ),
        (
            'data: {"choices": [{"delta": {"content": "x"}, "finish_reason": 5}]}\n\n',
            "finish reason",
        ),
        (
            'data: {"choices": [{"delta": {"content": "x"}, "finish_reason": ""}]}\n\n',
            "ended before",
        ),
        ("data: \n\n", "malformed"),
        ("data\n\n", "malformed"),
    ],
)
async def test_malformed_stream_chunks_raise_response_error(
    body: str, expected_fragment: str
) -> None:
    provider = content_provider(body)
    _, error = await stream_error(provider)
    assert type(error) is ProviderResponseError
    assert expected_fragment in str(error)


@pytest.mark.parametrize(
    ("payload", "expected"),
    [
        ({"error": {"message": f"Quota exceeded for {API_KEY}"}}, "Quota exceeded for [REDACTED]"),
        ({"error": "boom"}, "boom"),
        ({"error": {"code": "bad_thing"}}, "bad_thing"),
        ({"error": {"unknown": 1}}, "unknown error"),
    ],
)
async def test_error_object_inside_stream_is_raised_and_redacted(
    payload: dict[str, Any], expected: str
) -> None:
    provider = content_provider(f"data: {json.dumps(payload)}\n\n")
    _, error = await stream_error(provider)
    assert type(error) is ProviderResponseError
    message = str(error)
    assert "error during streaming" in message
    assert expected in message
    assert API_KEY not in message


async def test_error_after_partial_text_preserves_events_before_raising() -> None:
    body = chunk_event("first ") + 'data: {"error": {"message": "stream broke"}}\n\n' + DONE
    provider = content_provider(body)
    events, error = await stream_error(provider)
    assert events == [TextDelta("first ")]
    assert type(error) is ProviderResponseError
    assert "stream broke" in str(error)


async def test_cancellation_propagates_and_closes_stream() -> None:
    stream = ChunkStream([chunk_event("one").encode("utf-8")], gate=asyncio.Event())
    provider = stream_provider(stream)
    received: list[str] = []
    got_first = asyncio.Event()

    async def consume() -> None:
        async for event in provider.stream_chat([ChatMessage(Role.USER, "hi")], model=MODEL):
            if isinstance(event, TextDelta):
                received.append(event.text)
                got_first.set()

    try:
        task = asyncio.create_task(consume())
        await asyncio.wait_for(got_first.wait(), timeout=2.0)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        assert received == ["one"]
        assert stream.closed
    finally:
        await provider.aclose()


async def test_closing_generator_early_closes_response_stream() -> None:
    stream = ChunkStream(
        [chunk_event("one").encode("utf-8"), chunk_event("two").encode("utf-8"), DONE.encode()]
    )
    provider = stream_provider(stream)
    generator = provider.stream_chat([ChatMessage(Role.USER, "hi")], model=MODEL)
    try:
        first = await generator.__anext__()
        assert first == TextDelta("one")
        await generator.aclose()
        assert stream.closed
    finally:
        await provider.aclose()


async def test_json_error_with_2xx_status_is_mapped_and_redacted() -> None:
    body = json.dumps({"error": {"message": f"Model not found for {API_KEY}"}})
    provider = content_provider(body, headers={"content-type": "application/json"})
    events, error = await stream_error(provider)
    assert events == []
    assert type(error) is ProviderResponseError
    message = str(error)
    assert "Model not found for [REDACTED]" in message
    assert "error instead of an event stream" in message
    assert API_KEY not in message


async def test_json_error_body_does_not_depend_on_content_type() -> None:
    body = json.dumps({"detail": f"Quota exceeded for {API_KEY}"})
    provider = content_provider(body)
    _, error = await stream_error(provider)
    assert type(error) is ProviderResponseError
    assert "Quota exceeded for [REDACTED]" in str(error)
    assert API_KEY not in str(error)


async def test_non_error_json_response_with_2xx_status_is_reported() -> None:
    body = json.dumps({"choices": [{"message": {"role": "assistant", "content": "hi"}}]})
    provider = content_provider(body, headers={"content-type": "application/json"})
    events, error = await stream_error(provider)
    assert events == []
    assert type(error) is ProviderResponseError
    assert "empty or non-streaming" in str(error)


async def test_malformed_chunk_closes_response_stream() -> None:
    stream = ChunkStream([b"data: not-json\n\n", DONE.encode("utf-8")])
    provider = stream_provider(stream)
    try:
        with pytest.raises(ProviderResponseError):
            async for _ in provider.stream_chat([ChatMessage(Role.USER, "hi")], model=MODEL):
                pass
        assert stream.closed
    finally:
        await provider.aclose()


async def test_deeply_nested_json_is_reported_as_malformed() -> None:
    body = 'data: {"nested":' + "[" * 10_000 + "]" * 10_000 + "}\n\n"
    provider = content_provider(body)
    events, error = await stream_error(provider)
    assert events == []
    assert type(error) is ProviderResponseError
    assert "malformed" in str(error)


async def test_undecodable_response_body_raises_response_error() -> None:
    headers = {**SSE_HEADERS, "content-encoding": "gzip"}
    provider = content_provider(b"this is not gzip data", headers=headers)
    events, error = await stream_error(provider)
    assert events == []
    assert type(error) is ProviderResponseError
    assert "decode" in str(error)


TRICKY_API_KEY = "sk-test+key/with=chars[1]%weird"


@pytest.mark.parametrize("status", [401, 403, 429, 500])
async def test_tricky_api_key_is_redacted_from_status_errors(status: int) -> None:
    body = json.dumps(
        {
            "error": {
                "message": (
                    f"Rejected key {TRICKY_API_KEY} / Authorization: Bearer {TRICKY_API_KEY}"
                )
            }
        }
    )
    provider, _ = status_provider(status, body, api_key=TRICKY_API_KEY)
    _, error = await stream_error(provider)
    message = str(error)
    assert TRICKY_API_KEY not in message
    assert TRICKY_API_KEY not in repr(error)
    assert "[REDACTED]" in message


async def test_tricky_api_key_is_redacted_from_stream_and_2xx_json_errors() -> None:
    sse_body = f'data: {{"error": {{"message": "bad {TRICKY_API_KEY}"}}}}\n\n'
    provider = content_provider(sse_body, api_key=TRICKY_API_KEY)
    _, error = await stream_error(provider)
    assert TRICKY_API_KEY not in str(error)
    assert "[REDACTED]" in str(error)

    json_body = json.dumps({"error": {"message": f"bad {TRICKY_API_KEY}"}})
    provider = content_provider(
        json_body,
        headers={"content-type": "application/json"},
        api_key=TRICKY_API_KEY,
    )
    _, error = await stream_error(provider)
    assert TRICKY_API_KEY not in str(error)
    assert "[REDACTED]" in str(error)


async def test_cancellation_before_first_chunk_closes_stream() -> None:
    started = asyncio.Event()
    stream = ChunkStream([], gate=asyncio.Event(), started=started)
    provider = stream_provider(stream)
    received: list[StreamEvent] = []

    async def consume() -> None:
        async for event in provider.stream_chat([ChatMessage(Role.USER, "hi")], model=MODEL):
            received.append(event)

    try:
        task = asyncio.create_task(consume())
        await asyncio.wait_for(started.wait(), timeout=2.0)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        assert received == []
        assert stream.closed
    finally:
        await provider.aclose()


async def test_aclose_is_idempotent() -> None:
    provider = content_provider(chunk_event("ok") + DONE)
    await provider.aclose()
    await provider.aclose()


async def test_provider_factory_enables_only_explicitly_configured_vision_route() -> None:
    text_only = create_provider(Settings(api_key=API_KEY))
    assert text_only.capabilities.supports_vision is False
    await text_only.aclose()

    with_vision = create_provider(
        Settings(
            api_key=API_KEY,
            vision_provider="openai_compatible",
            vision_model="provider/image-capable-model",
        )
    )
    assert with_vision.capabilities.supports_vision is True
    await with_vision.aclose()
