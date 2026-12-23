"""Tests for the hosted FastAPI proxy (mocked provider requests, no network)."""

from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator, Callable

import api.main as api_main
import httpx
import pytest
from api.main import app
from fastapi.testclient import TestClient

API_KEY = "sk-test-secret-key"


class AsyncBytes(httpx.AsyncByteStream):
    def __init__(self, chunks: list[bytes], *, fail_after: BaseException | None = None) -> None:
        self._chunks = chunks
        self._fail_after = fail_after
        self.closed = False

    async def __aiter__(self) -> AsyncIterator[bytes]:
        for chunk in self._chunks:
            yield chunk
        if self._fail_after is not None:
            raise self._fail_after

    async def aclose(self) -> None:
        self.closed = True


def install_transport(
    monkeypatch: pytest.MonkeyPatch,
    handler: Callable[[httpx.Request], httpx.Response],
) -> list[httpx.Request]:
    captured: list[httpx.Request] = []
    transport = httpx.MockTransport(handler)

    def make_client() -> httpx.AsyncClient:
        return httpx.AsyncClient(transport=transport, follow_redirects=False)

    monkeypatch.setattr(api_main, "_make_client", make_client)
    return captured


def test_health_and_cors_preflight_for_deployed_origin() -> None:
    client = TestClient(app)
    health = client.get("/api/health")
    assert health.status_code == 200
    assert health.json()["status"] == "ok"

    preflight = client.options(
        "/api/chat/completions",
        headers={
            "Origin": "https://larpsociety.ir",
            "Access-Control-Request-Method": "POST",
            "Access-Control-Request-Headers": "content-type,x-api-key",
        },
    )
    assert preflight.status_code == 200
    assert preflight.headers["access-control-allow-origin"] == "https://larpsociety.ir"
    allow_headers = preflight.headers["access-control-allow-headers"].lower()
    assert "x-api-key" in allow_headers
    assert "content-type" in allow_headers

    local = client.options(
        "/api/test",
        headers={
            "Origin": "http://localhost:5173",
            "Access-Control-Request-Method": "POST",
            "Access-Control-Request-Headers": "content-type,x-api-key",
        },
    )
    assert local.status_code == 200
    assert local.headers["access-control-allow-origin"] == "http://localhost:5173"

    denied = client.options(
        "/api/test",
        headers={
            "Origin": "https://evil.example",
            "Access-Control-Request-Method": "POST",
        },
    )
    assert "access-control-allow-origin" not in denied.headers


def test_endpoints_require_an_api_key() -> None:
    client = TestClient(app)
    models_response = client.get("/api/models")
    assert models_response.status_code == 401
    assert "API key" in models_response.json()["detail"]

    test_response = client.post("/api/test", json={})
    assert test_response.status_code == 401
    assert "API key" in test_response.json()["detail"]

    chat_response = client.post(
        "/api/chat/completions",
        json={"messages": [{"role": "user", "content": "Hi"}]},
    )
    assert chat_response.status_code == 401
    assert "API key" in chat_response.json()["detail"]


def test_real_connection_test_calls_provider_with_key_and_model(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200,
            json={
                "model": "deepseek/deepseek-v4.1-flash-1214-free",
                "choices": [{"message": {"content": "L.A.R.P.Y. online"}}],
            },
        )

    captured = install_transport(monkeypatch, handler)
    client = TestClient(app)
    response = client.post(
        "/api/test",
        headers={"X-API-Key": API_KEY},
        json={"model": "deepseek/deepseek-v4.1-flash-1214-free"},
    )
    assert response.status_code == 200
    assert response.json() == {
        "status": "ok",
        "model": "deepseek/deepseek-v4.1-flash-1214-free",
        "reply": "L.A.R.P.Y. online",
    }
    assert len(captured) == 1
    request = captured[0]
    assert request.url.path == "/v1/chat/completions"
    assert request.headers["authorization"] == f"Bearer {API_KEY}"
    body = json.loads(request.content)
    assert body["stream"] is False
    assert body["model"] == "deepseek/deepseek-v4.1-flash-1214-free"
    assert body["max_tokens"] >= 64


def test_connection_test_errors_are_useful_and_redact_key(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    install_transport(
        monkeypatch,
        lambda request: httpx.Response(
            401,
            json={"error": {"message": f"Invalid API key provided: {API_KEY}"}},
        ),
    )
    client = TestClient(app)
    response = client.post("/api/test", headers={"X-API-Key": API_KEY}, json={})
    assert response.status_code == 401
    detail = response.json()["detail"]
    assert "Invalid API key" in detail
    assert API_KEY not in detail
    assert "[REDACTED]" in detail


def test_connection_test_handles_unsupported_model_timeout_and_empty_reply(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = TestClient(app)

    install_transport(
        monkeypatch,
        lambda request: httpx.Response(404, json={"error": {"message": "model not found"}}),
    )
    unsupported = client.post("/api/test", headers={"X-API-Key": API_KEY}, json={})
    assert unsupported.status_code == 404
    assert "model not found" in unsupported.json()["detail"]

    def timeout(request: httpx.Request) -> httpx.Response:
        raise httpx.ReadTimeout("slow provider", request=request)

    install_transport(monkeypatch, timeout)
    timed_out = client.post("/api/test", headers={"X-API-Key": API_KEY}, json={})
    assert timed_out.status_code == 504
    assert "timed out" in timed_out.json()["detail"]

    install_transport(
        monkeypatch,
        lambda request: httpx.Response(200, json={"choices": [{"message": {"content": ""}}]}),
    )
    empty = client.post("/api/test", headers={"X-API-Key": API_KEY}, json={})
    assert empty.status_code == 502
    assert "empty test response" in empty.json()["detail"]

    install_transport(
        monkeypatch,
        lambda request: httpx.Response(200, content=b"<html>not json</html>"),
    )
    invalid = client.post("/api/test", headers={"X-API-Key": API_KEY}, json={})
    assert invalid.status_code == 502
    assert "invalid JSON" in invalid.json()["detail"]


def test_chat_proxy_streams_sse_and_forces_streaming(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    events = [
        b'data: {"choices":[{"delta":{"content":"Hel"}}]}\n\n',
        b'data: {"choices":[{"delta":{"content":"lo"}}]}\n\n',
        b"data: [DONE]\n\n",
    ]

    def handler(request: httpx.Request) -> httpx.Response:
        captured.append(request)
        return httpx.Response(
            200,
            headers={"content-type": "text/event-stream"},
            stream=AsyncBytes(events),
        )

    captured = install_transport(monkeypatch, handler)
    client = TestClient(app)
    response = client.post(
        "/api/chat/completions",
        headers={"X-API-Key": API_KEY},
        json={
            "model": "deepseek/deepseek-v4.1-flash-1214-free",
            "messages": [{"role": "user", "content": "Hi"}],
            "stream": False,
        },
    )
    assert response.status_code == 200
    assert response.headers["content-type"].startswith("text/event-stream")
    assert b"Hel" in response.content
    assert b"[DONE]" in response.content
    request = captured[0]
    assert request.url.path == "/v1/chat/completions"
    body = json.loads(request.content)
    assert body["stream"] is True
    assert body["messages"] == [{"role": "user", "content": "Hi"}]
    assert request.headers["authorization"] == f"Bearer {API_KEY}"


def test_chat_proxy_rejects_invalid_role_and_redacts_upstream_errors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = TestClient(app)
    invalid = client.post(
        "/api/chat/completions",
        headers={"X-API-Key": API_KEY},
        json={"messages": [{"role": "tool", "content": "nope"}]},
    )
    assert invalid.status_code == 422

    install_transport(
        monkeypatch,
        lambda request: httpx.Response(
            429,
            json={"error": {"message": f"rate limited for {API_KEY}"}},
        ),
    )
    limited = client.post(
        "/api/chat/completions",
        headers={"X-API-Key": API_KEY},
        json={"messages": [{"role": "user", "content": "Hi"}]},
    )
    assert limited.status_code == 429
    detail = limited.json()["detail"]
    assert "rate limited" in detail
    assert API_KEY not in detail
    assert "[REDACTED]" in detail


async def test_chat_proxy_closes_upstream_when_client_disconnects(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    stream = AsyncBytes([b'data: {"choices":[{"delta":{"content":"Hel"}}]}\n\n'])

    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(
            200,
            headers={"content-type": "text/event-stream"},
            stream=stream,
        )

    install_transport(monkeypatch, handler)
    transport = httpx.ASGITransport(app=app)
    async with (
        httpx.AsyncClient(transport=transport, base_url="http://test") as client,
        client.stream(
            "POST",
            "/api/chat/completions",
            headers={"X-API-Key": API_KEY},
            json={"messages": [{"role": "user", "content": "Hi"}]},
        ) as response,
    ):
        assert response.status_code == 200
        async for chunk in response.aiter_bytes():
            assert b"Hel" in chunk
            break
    await asyncio.sleep(0.05)
    assert stream.closed
