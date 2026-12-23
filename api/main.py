"""L.A.R.P.Y. hosted API proxy.

The browser supplies its own provider key per request. This service never stores,
logs, or returns that key. It fixes browser CORS by making provider requests server-side.
"""

from __future__ import annotations

import json
import os
import re
import time
from collections.abc import AsyncIterator
from typing import Any, Literal
from urllib.parse import urlsplit

import httpx
from fastapi import FastAPI, Header, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse, StreamingResponse
from pydantic import BaseModel, Field, field_validator, model_validator

APP_ORIGIN = os.getenv("APP_ORIGIN", "https://larpsociety.ir").rstrip("/")
ALLOWED_ORIGINS = list(
    dict.fromkeys(
        [
            APP_ORIGIN,
            "https://larpsociety.ir",
            "https://www.larpsociety.ir",
            "https://sahandkhodayi.github.io",
            "http://localhost:8000",
            "http://127.0.0.1:8000",
            "http://localhost:5173",
            "http://127.0.0.1:5173",
        ]
    )
)
# Verified against TokenRouter on 2026-12-23: this is the endpoint that accepts
# the user's sk-... TokenRouter key. api.tokenrouter.io expects a different
# (tr_...) key format. Keep it configurable through PROVIDER_BASE_URL.
PROVIDER_BASE_URL = os.getenv("PROVIDER_BASE_URL", "https://api.tokenrouter.com/v1").rstrip("/")
DEFAULT_MODEL = os.getenv("DEFAULT_MODEL", "deepseek/deepseek-v4.1-flash-1214-free")


def _read_timeout() -> float:
    raw = os.getenv("PROVIDER_TIMEOUT", "180")
    try:
        value = float(raw)
    except ValueError:
        return 180.0
    return value if 5.0 <= value <= 600.0 else 180.0


TIMEOUT = httpx.Timeout(connect=15.0, read=_read_timeout(), write=30.0, pool=15.0)
MAX_MESSAGE_CHARS = 100_000
MAX_TOTAL_CHARS = 200_000
MAX_REQUEST_BYTES = 1_000_000

_BEARER_RE = re.compile(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+")


class RequestSizeLimitMiddleware:
    """Reject oversized request bodies before they are parsed into model objects."""

    def __init__(self, app: Any, max_bytes: int = MAX_REQUEST_BYTES) -> None:
        self.app = app
        self.max_bytes = max_bytes

    async def __call__(self, scope: dict[str, Any], receive: Any, send: Any) -> None:
        if scope.get("type") != "http" or scope.get("method") not in ("POST", "PUT", "PATCH"):
            await self.app(scope, receive, send)
            return
        for raw_name, raw_value in scope.get("headers", []):
            if raw_name.lower() != b"content-length":
                continue
            try:
                declared = int(raw_value)
            except (TypeError, ValueError):
                continue
            if declared > self.max_bytes:
                response = JSONResponse(
                    status_code=413,
                    content={"detail": "Request body is too large."},
                )
                await response(scope, receive, send)
                return

        body = bytearray()
        while True:
            message = await receive()
            if message.get("type") == "http.disconnect":
                return
            if message.get("type") != "http.request":
                continue
            chunk = message.get("body", b"")
            if len(body) + len(chunk) > self.max_bytes:
                response = JSONResponse(
                    status_code=413,
                    content={"detail": "Request body is too large."},
                )
                await response(scope, receive, send)
                return
            body.extend(chunk)
            if not message.get("more_body", False):
                break

        buffered = bytes(body)
        replayed = False

        async def replay_receive() -> dict[str, Any]:
            nonlocal replayed
            if not replayed:
                replayed = True
                return {"type": "http.request", "body": buffered, "more_body": False}
            return await receive()

        await self.app(scope, replay_receive, send)


app = FastAPI(title="L.A.R.P.Y. API", version="1.1.0")
app.add_middleware(RequestSizeLimitMiddleware)
app.add_middleware(
    CORSMiddleware,
    allow_origins=ALLOWED_ORIGINS,
    allow_origin_regex=r"https?://(localhost|127\.0\.0\.1)(:\d+)?",
    allow_credentials=False,
    allow_methods=["GET", "POST", "OPTIONS"],
    allow_headers=["Content-Type", "X-API-Key"],
)


def _validate_model_id(value: str) -> str:
    if any(ord(ch) < 32 or ord(ch) == 127 or ch.isspace() for ch in value):
        raise ValueError("Model id must not contain whitespace or control characters.")
    return value


class Message(BaseModel):
    role: Literal["system", "user", "assistant"]
    content: str | list[dict[str, Any]]

    @field_validator("content")
    @classmethod
    def validate_content(cls, value: str | list[dict[str, Any]]) -> str | list[dict[str, Any]]:
        if isinstance(value, str):
            if len(value) > MAX_MESSAGE_CHARS:
                raise ValueError(f"Message content is too long (max {MAX_MESSAGE_CHARS} chars).")
            return value
        if len(value) > 32:
            raise ValueError("Message content has too many parts.")
        return value


class TestRequest(BaseModel):
    model: str = Field(default=DEFAULT_MODEL, min_length=1, max_length=200)

    @field_validator("model")
    @classmethod
    def validate_model(cls, value: str) -> str:
        return _validate_model_id(value)


class ChatRequest(BaseModel):
    model: str = Field(default=DEFAULT_MODEL, min_length=1, max_length=200)
    messages: list[Message] = Field(min_length=1, max_length=100)
    stream: bool = True
    temperature: float | None = Field(default=0.7, ge=0, le=2)
    max_tokens: int | None = Field(default=2048, ge=1, le=32768)

    @field_validator("model")
    @classmethod
    def validate_model(cls, value: str) -> str:
        return _validate_model_id(value)

    @model_validator(mode="after")
    def validate_total_size(self) -> ChatRequest:
        total = 0
        for message in self.messages:
            if isinstance(message.content, str):
                total += len(message.content)
            else:
                total += len(json.dumps(message.content))
        if total > MAX_TOTAL_CHARS:
            raise ValueError(f"Conversation payload is too large (max {MAX_TOTAL_CHARS} chars).")
        return self


def require_key(value: str | None) -> str:
    key = (value or "").strip()
    if not key or len(key) > 4096 or any(c.isspace() for c in key):
        raise HTTPException(
            status_code=401, detail="Add a valid provider API key in L.A.R.P.Y. settings."
        )
    return key


def redact(text: str, key: str) -> str:
    """Remove the request key and any bearer token from text returned to the browser."""
    cleaned = text.replace(key, "[REDACTED]") if key else text
    cleaned = _BEARER_RE.sub("Bearer [REDACTED]", cleaned)
    return " ".join(cleaned.split())[:500]


def safe_error(response: httpx.Response, key: str = "") -> str:
    try:
        body = response.json()
        err = body.get("error", body) if isinstance(body, dict) else body
        if isinstance(err, dict):
            detail = err.get("message") or err.get("detail") or str(err)
        else:
            detail = str(err)
    except (ValueError, json.JSONDecodeError):
        raw = response.text if response.content else "Provider request failed."
        detail = raw[:500]
    return redact(str(detail), key) or f"Provider request failed (HTTP {response.status_code})."


def _make_client() -> httpx.AsyncClient:
    return httpx.AsyncClient(timeout=TIMEOUT, follow_redirects=False)


def _provider_http_error(response: httpx.Response, key: str) -> HTTPException:
    status = response.status_code
    detail = safe_error(response, key)
    if 300 <= status < 400:
        return HTTPException(
            status_code=502,
            detail=(
                f"Provider returned an unexpected redirect (HTTP {status}). "
                "Check PROVIDER_BASE_URL."
            ),
        )
    if not 400 <= status <= 599:
        return HTTPException(
            status_code=502,
            detail=detail or f"Provider returned an unexpected HTTP status ({status}).",
        )
    headers: dict[str, str] | None = None
    if status == 429:
        retry_after = response.headers.get("retry-after")
        if retry_after:
            headers = {"Retry-After": retry_after}
    return HTTPException(status_code=status, detail=detail, headers=headers)


def _provider_url(path: str) -> str:
    return f"{PROVIDER_BASE_URL}{path}"


def _provider_label(base_url: str) -> str:
    host = (urlsplit(base_url).hostname or "").lower()
    if host == "tokenrouter.com" or host.endswith(".tokenrouter.com"):
        return "TokenRouter"
    if host == "tokenrouter.io" or host.endswith(".tokenrouter.io"):
        return "TokenRouter"
    return "OpenAI-compatible"


@app.get("/")
@app.get("/api/health")
async def health() -> dict[str, str]:
    return {
        "status": "ok",
        "service": "larpy-api",
        "provider": _provider_label(PROVIDER_BASE_URL),
        "default_model": DEFAULT_MODEL,
    }


@app.get("/api/models")
async def models(x_api_key: str | None = Header(default=None)) -> Any:
    key = require_key(x_api_key)
    try:
        async with _make_client() as client:
            response = await client.get(
                _provider_url("/models"), headers={"Authorization": f"Bearer {key}"}
            )
        if not response.is_success:
            raise _provider_http_error(response, key)
        try:
            return response.json()
        except ValueError as exc:
            raise HTTPException(status_code=502, detail="Provider returned invalid JSON.") from exc
    except HTTPException:
        raise
    except httpx.TimeoutException as exc:
        raise HTTPException(status_code=504, detail="Provider timed out listing models.") from exc
    except httpx.HTTPError as exc:
        raise HTTPException(
            status_code=502, detail=f"Provider connection failed: {type(exc).__name__}"
        ) from exc


@app.post("/api/test")
async def test_provider(
    payload: TestRequest, x_api_key: str | None = Header(default=None)
) -> dict[str, Any]:
    """Make a tiny non-streaming completion to verify key, route, and model together."""
    key = require_key(x_api_key)
    started = time.perf_counter()
    try:
        async with _make_client() as client:
            response = await client.post(
                _provider_url("/chat/completions"),
                headers={"Authorization": f"Bearer {key}"},
                json={
                    "model": payload.model,
                    "messages": [
                        {"role": "user", "content": "Reply with exactly: L.A.R.P.Y. online"}
                    ],
                    "max_tokens": 128,
                    "stream": False,
                },
            )
        if not response.is_success:
            raise _provider_http_error(response, key)
        try:
            data = response.json()
        except ValueError as exc:
            raise HTTPException(status_code=502, detail="Provider returned invalid JSON.") from exc
        if not isinstance(data, dict):
            raise HTTPException(status_code=502, detail="Provider returned an unexpected response.")
        choices = data.get("choices")
        first = choices[0] if isinstance(choices, list) and choices else None
        message = first.get("message") if isinstance(first, dict) else None
        answer = message.get("content") if isinstance(message, dict) else None
        if not isinstance(answer, str) or not answer.strip():
            raise HTTPException(
                status_code=502,
                detail=(
                    "Provider returned an empty test response. The model may be unavailable "
                    "or may require a higher token limit."
                ),
            )
        return {
            "status": "ok",
            "model": redact(str(data.get("model", payload.model)), key),
            "reply": redact(answer.strip(), key)[:120],
            "latency_ms": int((time.perf_counter() - started) * 1000),
        }
    except HTTPException:
        raise
    except httpx.TimeoutException as exc:
        raise HTTPException(
            status_code=504, detail="Provider timed out during connection test."
        ) from exc
    except httpx.HTTPError as exc:
        raise HTTPException(
            status_code=502, detail=f"Provider network error: {type(exc).__name__}"
        ) from exc


@app.post("/api/chat/completions")
async def chat(
    payload: ChatRequest, x_api_key: str | None = Header(default=None)
) -> StreamingResponse:
    key = require_key(x_api_key)
    body = payload.model_dump()
    body["messages"] = [m.model_dump() for m in payload.messages]
    body["stream"] = True
    client = _make_client()
    try:
        request = client.build_request(
            "POST",
            _provider_url("/chat/completions"),
            headers={
                "Authorization": f"Bearer {key}",
                "Accept": "text/event-stream",
                "Accept-Encoding": "identity",
            },
            json=body,
        )
        response = await client.send(request, stream=True)
    except httpx.TimeoutException as exc:
        await client.aclose()
        raise HTTPException(status_code=504, detail="Provider timed out. Try again.") from exc
    except httpx.HTTPError as exc:
        await client.aclose()
        raise HTTPException(
            status_code=502, detail=f"Provider network error: {type(exc).__name__}"
        ) from exc
    except Exception:
        await client.aclose()
        raise
    if not response.is_success:
        await response.aread()
        error = _provider_http_error(response, key)
        await response.aclose()
        await client.aclose()
        raise error

    async def relay() -> AsyncIterator[bytes]:
        try:
            async for chunk in response.aiter_bytes():
                yield chunk
        except httpx.HTTPError:
            interrupted = b'data: {"error":{"message":"Provider stream interrupted."}}\n\n'
            yield interrupted
        finally:
            await response.aclose()
            await client.aclose()

    return StreamingResponse(
        relay(),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-cache, no-transform", "X-Accel-Buffering": "no"},
    )
