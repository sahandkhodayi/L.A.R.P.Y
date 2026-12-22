"""L.A.R.P.Y. hosted API proxy.

The browser supplies its own provider key per request. This service never stores,
logs, or returns that key. It fixes browser CORS by making provider requests server-side.
"""
from __future__ import annotations

import json
import os
from collections.abc import AsyncIterator
from typing import Any

import httpx
from fastapi import FastAPI, Header, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import StreamingResponse
from pydantic import BaseModel, Field

APP_ORIGIN = os.getenv("APP_ORIGIN", "https://larpsociety.ir").rstrip("/")
ALLOWED_ORIGINS = list(dict.fromkeys([
    APP_ORIGIN,
    "https://larpsociety.ir",
    "http://larpsociety.ir",
    "https://www.larpsociety.ir",
    "http://www.larpsociety.ir",
    "https://sahandkhodayi.github.io",
    "http://localhost:8000",
    "http://127.0.0.1:8000",
]))
PROVIDER_BASE_URL = os.getenv("PROVIDER_BASE_URL", "https://api.tokenrouter.io/v1").rstrip("/")
DEFAULT_MODEL = os.getenv("DEFAULT_MODEL", "deepseek/deepseek-v4.1-flash-1214-free")
TIMEOUT = httpx.Timeout(connect=15.0, read=180.0, write=30.0, pool=15.0)

app = FastAPI(title="L.A.R.P.Y. API", version="1.0.0")
app.add_middleware(
    CORSMiddleware,
    allow_origins=ALLOWED_ORIGINS,
    allow_credentials=False,
    allow_methods=["GET", "POST", "OPTIONS"],
    allow_headers=["Content-Type", "X-API-Key"],
)

class Message(BaseModel):
    role: str
    content: str | list[dict[str, Any]]

class TestRequest(BaseModel):
    model: str = Field(default=DEFAULT_MODEL, min_length=1, max_length=200)

class ChatRequest(BaseModel):
    model: str = Field(default=DEFAULT_MODEL, min_length=1, max_length=200)
    messages: list[Message] = Field(min_length=1, max_length=100)
    stream: bool = True
    temperature: float | None = Field(default=0.7, ge=0, le=2)
    max_tokens: int | None = Field(default=2048, ge=1, le=32768)

def require_key(value: str | None) -> str:
    key = (value or "").strip()
    if not key or len(key) > 4096 or any(c.isspace() for c in key):
        raise HTTPException(status_code=401, detail="Add a valid provider API key in L.A.R.P.Y. settings.")
    return key

def safe_error(response: httpx.Response) -> str:
    try:
        body = response.json()
        err = body.get("error", body) if isinstance(body, dict) else body
        if isinstance(err, dict):
            detail = err.get("message") or err.get("detail") or str(err)
        else:
            detail = str(err)
    except (ValueError, json.JSONDecodeError):
        detail = response.text[:500]
    return " ".join(str(detail).split())[:500]

@app.get("/")
@app.get("/api/health")
async def health() -> dict[str, str]:
    return {"status": "ok", "service": "larpy-api", "provider": "TokenRouter", "default_model": DEFAULT_MODEL}

@app.get("/api/models")
async def models(x_api_key: str | None = Header(default=None)) -> Any:
    key = require_key(x_api_key)
    try:
        async with httpx.AsyncClient(timeout=TIMEOUT, follow_redirects=False) as client:
            response = await client.get(f"{PROVIDER_BASE_URL}/models", headers={"Authorization": f"Bearer {key}"})
        if response.is_error:
            raise HTTPException(status_code=response.status_code, detail=safe_error(response))
        return response.json()
    except httpx.HTTPError as exc:
        raise HTTPException(status_code=502, detail=f"Provider connection failed: {type(exc).__name__}") from exc

@app.post("/api/test")
async def test_provider(payload: TestRequest, x_api_key: str | None = Header(default=None)) -> dict[str, str]:
    """Make a tiny non-streaming completion to verify key, route, and model together."""
    key = require_key(x_api_key)
    try:
        async with httpx.AsyncClient(timeout=TIMEOUT, follow_redirects=False) as client:
            response = await client.post(
                f"{PROVIDER_BASE_URL}/chat/completions",
                headers={"Authorization": f"Bearer {key}"},
                json={
                    "model": payload.model,
                    "messages": [{"role": "user", "content": "Reply with exactly: L.A.R.P.Y. online"}],
                    "max_tokens": 24,
                    "stream": False,
                },
            )
        if response.is_error:
            raise HTTPException(status_code=response.status_code, detail=safe_error(response))
        data = response.json()
        answer = data.get("choices", [{}])[0].get("message", {}).get("content", "")
        if not isinstance(answer, str) or not answer.strip():
            raise HTTPException(status_code=502, detail="Provider returned an empty test response.")
        return {"status": "ok", "model": str(data.get("model", payload.model)), "reply": answer.strip()[:120]}
    except httpx.TimeoutException as exc:
        raise HTTPException(status_code=504, detail="Provider timed out during connection test.") from exc
    except httpx.HTTPError as exc:
        raise HTTPException(status_code=502, detail=f"Provider network error: {type(exc).__name__}") from exc

@app.post("/api/chat/completions")
async def chat(payload: ChatRequest, x_api_key: str | None = Header(default=None)) -> StreamingResponse:
    key = require_key(x_api_key)
    body = payload.model_dump()
    body["messages"] = [m.model_dump() for m in payload.messages]
    body["stream"] = True
    client = httpx.AsyncClient(timeout=TIMEOUT, follow_redirects=False)
    request = client.build_request(
        "POST",
        f"{PROVIDER_BASE_URL}/chat/completions",
        headers={"Authorization": f"Bearer {key}", "Accept": "text/event-stream"},
        json=body,
    )
    try:
        response = await client.send(request, stream=True)
    except httpx.TimeoutException as exc:
        await client.aclose()
        raise HTTPException(status_code=504, detail="Provider timed out. Try again.") from exc
    except httpx.HTTPError as exc:
        await client.aclose()
        raise HTTPException(status_code=502, detail=f"Provider network error: {type(exc).__name__}") from exc
    if response.is_error:
        detail = await response.aread()
        message = safe_error(response)
        status = response.status_code
        await response.aclose()
        await client.aclose()
        raise HTTPException(status_code=status, detail=message)

    async def relay() -> AsyncIterator[bytes]:
        try:
            async for chunk in response.aiter_raw():
                yield chunk
        finally:
            await response.aclose()
            await client.aclose()

    return StreamingResponse(
        relay(),
        media_type="text/event-stream",
        headers={"Cache-Control": "no-cache, no-transform", "X-Accel-Buffering": "no"},
    )
