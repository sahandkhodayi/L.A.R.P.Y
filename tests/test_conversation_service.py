"""Tests for the UI-agnostic conversation service."""

from __future__ import annotations

import asyncio
import base64
import hashlib
import io
from collections.abc import AsyncIterator, Sequence
from datetime import UTC, datetime
from pathlib import Path

import pytest
from PIL import Image

from larpy.config import DEFAULT_MODEL
from larpy.conversation.service import ConversationService
from larpy.errors import (
    ConversationNotFoundError,
    InvalidInputError,
    ProviderConnectionError,
    ProviderResponseError,
    StorageError,
)
from larpy.models import (
    ChatMessage,
    Conversation,
    ConversationSummary,
    MessageSource,
    Role,
    StoredMessage,
    StreamComplete,
    StreamEvent,
    TextDelta,
)
from larpy.providers.base import ProviderCapabilities
from larpy.storage.sqlite import SQLiteConversationStore
from tests.conftest import FakeProvider, chunks_handler

SYSTEM_PROMPT = "You are a test assistant."


def make_service(
    store: SQLiteConversationStore | ConversationStoreDouble,
    provider: FakeProvider,
    *,
    model: str = DEFAULT_MODEL,
    system_prompt: str = SYSTEM_PROMPT,
) -> ConversationService:
    return ConversationService(
        store=store,
        provider=provider,
        model=model,
        system_prompt=system_prompt,
    )


async def collect_turn(service: ConversationService, text: str) -> list[str]:
    return [chunk async for chunk in service.stream_reply(text)]


def stored_pairs(store: SQLiteConversationStore, conversation_id: int) -> list[tuple[Role, str]]:
    return [(message.role, message.content) for message in store.get_messages(conversation_id)]

def create_image_extraction(
    store: SQLiteConversationStore, tmp_path: Path
) -> tuple[int, bytes, MessageSource]:
    buffer = io.BytesIO()
    Image.new("RGB", (4, 3), (12, 34, 56)).save(buffer, format="PNG")
    image_bytes = buffer.getvalue()
    image_path = tmp_path / "captured.png"
    image_path.write_bytes(image_bytes)
    extraction = store.create_extraction(
        capture_id="a" * 32,
        captured_at=datetime.now(UTC),
        source_kind="screen_region",
        source_label="Screenshot",
        image_sha256=hashlib.sha256(image_bytes).hexdigest(),
        width=4,
        height=3,
    )
    store.set_extraction_image(
        extraction.id,
        image_path=str(image_path),
        image_sha256=extraction.image_sha256,
    )
    return (
        extraction.id,
        image_bytes,
        MessageSource(kind="image", label=extraction.source_label, extraction_id=extraction.id),
    )


async def test_first_turn_streams_and_persists(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Hello", " world"))
    service = make_service(store, fake_provider)

    chunks = await collect_turn(service, "Explain gravity")

    assert chunks == ["Hello", " world"]
    assert service.provider_name == "fake"
    assert service.capabilities == ProviderCapabilities(
        supports_streaming=True, supports_vision=False
    )
    conversation = service.conversation
    assert conversation is not None
    assert conversation.title == "Explain gravity"
    assert service.messages == [
        ChatMessage(Role.USER, "Explain gravity"),
        ChatMessage(Role.ASSISTANT, "Hello world"),
    ]
    assert stored_pairs(store, conversation.id) == [
        (Role.USER, "Explain gravity"),
        (Role.ASSISTANT, "Hello world"),
    ]
    assert len(fake_provider.requests) == 1
    request = fake_provider.requests[0]
    assert request.model == DEFAULT_MODEL
    assert request.messages == [
        ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
        ChatMessage(Role.USER, "Explain gravity"),
    ]


async def test_second_turn_includes_conversation_history(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("First reply"))
    fake_provider.push(chunks_handler("Second reply"))
    service = make_service(store, fake_provider)

    await collect_turn(service, "First question")
    first_conversation = service.conversation
    chunks = await collect_turn(service, "Second question")

    assert chunks == ["Second reply"]
    assert service.conversation is not None
    assert first_conversation is not None
    assert service.conversation.id == first_conversation.id
    assert fake_provider.requests[1].messages == [
        ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
        ChatMessage(Role.USER, "First question"),
        ChatMessage(Role.ASSISTANT, "First reply"),
        ChatMessage(Role.USER, "Second question"),
    ]
    assert first_conversation is not None
    assert stored_pairs(store, first_conversation.id) == [
        (Role.USER, "First question"),
        (Role.ASSISTANT, "First reply"),
        (Role.USER, "Second question"),
        (Role.ASSISTANT, "Second reply"),
    ]


async def test_empty_system_prompt_is_omitted(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("ok"))
    service = make_service(store, fake_provider, system_prompt="   ")

    await collect_turn(service, "Hello")

    assert fake_provider.requests[0].messages == [ChatMessage(Role.USER, "Hello")]


async def test_user_text_is_trimmed_before_sending_and_storing(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("ok"))
    service = make_service(store, fake_provider)

    await collect_turn(service, "  Hello there \n")

    conversation = service.conversation
    assert conversation is not None
    assert conversation.title == "Hello there"
    assert fake_provider.requests[0].messages[-1] == ChatMessage(Role.USER, "Hello there")
    assert stored_pairs(store, conversation.id)[0] == (Role.USER, "Hello there")


async def test_title_is_single_line_and_truncated(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("ok"))
    service = make_service(store, fake_provider)
    text = "line one\nline two " + "word " * 30

    await collect_turn(service, text)

    conversation = service.conversation
    assert conversation is not None
    title = conversation.title
    assert "\n" not in title
    assert len(title) <= 60
    assert title.endswith("...")
    assert title.startswith("line one line two word")


@pytest.mark.parametrize("text", ["", "   ", "\n\t "])
async def test_empty_message_is_rejected_without_side_effects(
    store: SQLiteConversationStore, fake_provider: FakeProvider, text: str
) -> None:
    service = make_service(store, fake_provider)

    with pytest.raises(InvalidInputError):
        await collect_turn(service, text)

    assert fake_provider.requests == []
    assert service.conversation is None
    assert service.messages == []
    assert store.list_conversations() == []


async def test_provider_failure_before_output_keeps_user_message_only(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler(error=ProviderConnectionError("Network down")))
    service = make_service(store, fake_provider)

    with pytest.raises(ProviderConnectionError, match="Network down"):
        await collect_turn(service, "Hello")

    conversation = service.conversation
    assert conversation is not None
    assert conversation.title == "Hello"
    assert service.messages == [ChatMessage(Role.USER, "Hello")]
    assert stored_pairs(store, conversation.id) == [(Role.USER, "Hello")]


async def test_provider_failure_mid_stream_does_not_persist_partial_reply(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Partial", error=ProviderConnectionError("dropped")))
    fake_provider.push(chunks_handler("Complete"))
    service = make_service(store, fake_provider)

    received: list[str] = []
    with pytest.raises(ProviderConnectionError, match="dropped"):
        async for chunk in service.stream_reply("Hello"):
            received.append(chunk)

    assert received == ["Partial"]
    conversation = service.conversation
    assert conversation is not None
    assert stored_pairs(store, conversation.id) == [(Role.USER, "Hello")]
    assert service.messages == [ChatMessage(Role.USER, "Hello")]

    result = await collect_turn(service, "Try again")

    assert result == ["Complete"]
    assert fake_provider.requests[1].messages == [
        ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
        ChatMessage(Role.USER, "Hello"),
        ChatMessage(Role.USER, "Try again"),
    ]
    assert stored_pairs(store, conversation.id) == [
        (Role.USER, "Hello"),
        (Role.USER, "Try again"),
        (Role.ASSISTANT, "Complete"),
    ]


@pytest.mark.parametrize(
    "chunks",
    [
        (),
        ("",),
        ("   ", "\n"),
    ],
)
async def test_empty_model_reply_raises_and_is_not_persisted(
    store: SQLiteConversationStore, fake_provider: FakeProvider, chunks: Sequence[str]
) -> None:
    fake_provider.push(chunks_handler(*chunks))
    service = make_service(store, fake_provider)

    with pytest.raises(ProviderResponseError, match="empty response"):
        await collect_turn(service, "Hello")

    conversation = service.conversation
    assert conversation is not None
    assert stored_pairs(store, conversation.id) == [(Role.USER, "Hello")]
    assert service.messages == [ChatMessage(Role.USER, "Hello")]


async def test_cancellation_mid_stream_does_not_persist_partial_reply(
    store: SQLiteConversationStore,
) -> None:
    chunk_yielded = asyncio.Event()
    handler_closed = False

    async def hanging_handler(
        messages: list[ChatMessage], model: str
    ) -> AsyncIterator[StreamEvent]:
        nonlocal handler_closed
        try:
            yield TextDelta("Partial")
            chunk_yielded.set()
            await asyncio.Event().wait()
            yield StreamComplete()
        finally:
            handler_closed = True

    provider = FakeProvider(hanging_handler)
    service = make_service(store, provider)

    received: list[str] = []

    async def consume() -> None:
        async for chunk in service.stream_reply("Hello"):
            received.append(chunk)

    task = asyncio.create_task(consume())
    await asyncio.wait_for(chunk_yielded.wait(), timeout=2.0)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task

    assert received == ["Partial"]
    assert handler_closed
    conversation = service.conversation
    assert conversation is not None
    assert stored_pairs(store, conversation.id) == [(Role.USER, "Hello")]
    assert service.messages == [ChatMessage(Role.USER, "Hello")]

    provider.push(chunks_handler("Recovered"))
    assert await collect_turn(service, "Again") == ["Recovered"]
    assert provider.requests[1].messages == [
        ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
        ChatMessage(Role.USER, "Hello"),
        ChatMessage(Role.USER, "Again"),
    ]


async def test_start_new_keeps_previous_conversation_in_history(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    service = make_service(store, fake_provider)

    await collect_turn(service, "First")
    first = service.conversation
    assert first is not None
    service.start_new()

    assert service.conversation is None
    assert service.messages == []
    assert [summary.conversation.id for summary in service.history()] == [first.id]

    await collect_turn(service, "Second")
    second = service.conversation
    assert second is not None
    assert second.id != first.id
    assert second.title == "Second"
    summaries = service.history()
    assert [summary.conversation.id for summary in summaries] == [second.id, first.id]
    assert [summary.message_count for summary in summaries] == [2, 2]
    assert service.history(limit=1) == [summaries[0]]

    loaded = service.load_conversation(first.id)
    assert loaded == [
        ChatMessage(Role.USER, "First"),
        ChatMessage(Role.ASSISTANT, "A1"),
    ]
    assert service.conversation == first


async def test_clear_current_deletes_conversation(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")
    conversation = service.conversation
    assert conversation is not None

    service.clear_current()

    assert service.conversation is None
    assert service.messages == []
    assert service.history() == []
    assert store.get_conversation(conversation.id) is None
    assert store.get_messages(conversation.id) == []
    service.clear_current()  # idempotent when there is no active conversation


async def test_clear_after_start_new_does_not_delete_saved_conversation(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")
    service.start_new()

    service.clear_current()

    assert len(service.history()) == 1


async def test_resume_latest_restores_most_recent_conversation(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    first_service = make_service(store, fake_provider)
    await collect_turn(first_service, "First")
    first_service.start_new()
    await collect_turn(first_service, "Second")
    second_conversation = first_service.conversation

    resumed_service = make_service(store, fake_provider)
    messages = resumed_service.resume_latest()

    assert resumed_service.conversation == second_conversation
    assert messages == [
        ChatMessage(Role.USER, "Second"),
        ChatMessage(Role.ASSISTANT, "A2"),
    ]
    assert resumed_service.messages == messages


async def test_resume_latest_on_empty_store(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    service = make_service(store, fake_provider)
    assert service.resume_latest() == []
    assert service.conversation is None


async def test_load_missing_conversation_raises_and_preserves_state(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")

    with pytest.raises(ConversationNotFoundError):
        service.load_conversation(999)

    assert service.conversation is not None
    assert service.messages == [
        ChatMessage(Role.USER, "First"),
        ChatMessage(Role.ASSISTANT, "A1"),
    ]


async def test_load_overlarge_conversation_id_raises_not_found(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    service = make_service(store, fake_provider)

    with pytest.raises(ConversationNotFoundError):
        service.load_conversation(2**70)

    assert service.conversation is None


async def test_set_model_switches_model_for_subsequent_requests(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("ok"))
    service = make_service(store, fake_provider)

    assert service.set_model("  other/model-v2  ") == "other/model-v2"
    assert service.model == "other/model-v2"
    await collect_turn(service, "Hello")

    assert fake_provider.requests[0].model == "other/model-v2"


@pytest.mark.parametrize("bad_model", ["", "   ", "has space", "line\nbreak", "m" * 201])
async def test_invalid_model_switch_keeps_previous_model(
    store: SQLiteConversationStore, fake_provider: FakeProvider, bad_model: str
) -> None:
    service = make_service(store, fake_provider)
    with pytest.raises(InvalidInputError):
        service.set_model(bad_model)
    assert service.model == DEFAULT_MODEL


def test_invalid_initial_model_raises(store: SQLiteConversationStore) -> None:
    provider = FakeProvider()
    with pytest.raises(InvalidInputError):
        make_service(store, provider, model="bad model")


async def test_aclose_closes_provider(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    service = make_service(store, fake_provider)
    await service.aclose()
    assert fake_provider.closed is True


async def test_long_conversation_keeps_full_history(
    store: SQLiteConversationStore,
) -> None:
    provider = FakeProvider()
    service = make_service(store, provider)
    turns = 80
    for index in range(turns):
        provider.push(chunks_handler(f"reply {index}"))
        user_text = f"question {index} " + "x" * 100
        assert await collect_turn(service, user_text) == [f"reply {index}"]

    conversation = service.conversation
    assert conversation is not None
    assert len(store.get_messages(conversation.id)) == turns * 2

    last_request = provider.requests[-1]
    assert len(last_request.messages) == 1 + (turns - 1) * 2 + 1
    assert last_request.messages[0] == ChatMessage(Role.SYSTEM, SYSTEM_PROMPT)
    assert last_request.messages[-1].role is Role.USER
    assert last_request.messages[-1].content.startswith(f"question {turns - 1} ")

    resumed_service = make_service(store, FakeProvider())
    resumed = resumed_service.resume_latest()
    assert len(resumed) == turns * 2
    assert resumed[0].content.startswith("question 0 ")
    assert resumed[-1] == ChatMessage(Role.ASSISTANT, f"reply {turns - 1}")


class ConversationStoreDouble:
    """Wraps a real store and injects failures on selected ``add_message`` calls."""

    def __init__(
        self,
        inner: SQLiteConversationStore,
        *,
        fail_on_add_calls: set[int] | None = None,
        fail_on_delete: bool = False,
    ) -> None:
        self._inner = inner
        self._fail_on_add_calls = fail_on_add_calls or set()
        self._fail_on_delete = fail_on_delete
        self.add_calls = 0
        self.deleted_ids: list[int] = []

    def create_conversation(self, title: str) -> Conversation:
        return self._inner.create_conversation(title)

    def get_conversation(self, conversation_id: int) -> Conversation | None:
        return self._inner.get_conversation(conversation_id)

    def get_latest_conversation(self) -> Conversation | None:
        return self._inner.get_latest_conversation()

    def list_conversations(self, limit: int = 20) -> list[ConversationSummary]:
        return self._inner.list_conversations(limit=limit)

    def add_message(self, conversation_id: int, role: Role, content: str) -> StoredMessage:
        self.add_calls += 1
        if self.add_calls in self._fail_on_add_calls:
            raise StorageError("disk full")
        return self._inner.add_message(conversation_id, role, content)

    def get_messages(self, conversation_id: int) -> list[StoredMessage]:
        return self._inner.get_messages(conversation_id)

    def delete_conversation(self, conversation_id: int) -> bool:
        self.deleted_ids.append(conversation_id)
        if self._fail_on_delete:
            raise StorageError("cannot delete")
        return self._inner.delete_conversation(conversation_id)

    def close(self) -> None:
        self._inner.close()


async def test_storage_failure_saving_first_user_message_cleans_up(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    flaky = ConversationStoreDouble(store, fail_on_add_calls={1})
    service = make_service(flaky, fake_provider)

    with pytest.raises(StorageError, match="disk full"):
        await collect_turn(service, "Hello")

    assert fake_provider.requests == []
    assert service.conversation is None
    assert service.messages == []
    assert store.list_conversations() == []
    assert len(flaky.deleted_ids) == 1


async def test_storage_failure_saving_assistant_message_keeps_user_turn(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Reply"))
    flaky = ConversationStoreDouble(store, fail_on_add_calls={2})
    service = make_service(flaky, fake_provider)

    received: list[str] = []
    with pytest.raises(StorageError, match="disk full"):
        async for chunk in service.stream_reply("Hello"):
            received.append(chunk)

    assert received == ["Reply"]
    conversation = service.conversation
    assert conversation is not None
    assert stored_pairs(store, conversation.id) == [(Role.USER, "Hello")]
    assert service.messages == [ChatMessage(Role.USER, "Hello")]


async def test_storage_failure_saving_follow_up_user_message_skips_provider(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    flaky = ConversationStoreDouble(store, fail_on_add_calls={3})
    service = make_service(flaky, fake_provider)
    await collect_turn(service, "First")

    with pytest.raises(StorageError, match="disk full"):
        await collect_turn(service, "Second")

    assert len(fake_provider.requests) == 1
    assert service.messages == [
        ChatMessage(Role.USER, "First"),
        ChatMessage(Role.ASSISTANT, "A1"),
    ]


async def test_message_records_carry_ids_and_timestamps(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Reply"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "Question")

    records = service.message_records
    assert [(record.role, record.content) for record in records] == [
        (Role.USER, "Question"),
        (Role.ASSISTANT, "Reply"),
    ]
    assert all(record.id > 0 for record in records)
    assert records[0].created_at.tzinfo is not None
    assert records[1].created_at.tzinfo is not None
    assert records[1].created_at >= records[0].created_at


async def test_rename_active_and_inactive_conversation(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")
    first = service.conversation
    assert first is not None
    service.start_new()
    await collect_turn(service, "Second")
    second = service.conversation
    assert second is not None

    renamed_second = service.rename_conversation(second.id, "  My   second chat \n")
    assert renamed_second.title == "My second chat"
    assert service.conversation == renamed_second

    renamed_first = service.rename_conversation(first.id, "Renamed first")
    assert renamed_first.title == "Renamed first"
    assert service.conversation is not None
    assert service.conversation.id == second.id
    assert store.get_conversation(first.id).title == "Renamed first"  # type: ignore[union-attr]


@pytest.mark.parametrize("bad_title", ["", "   ", "\n\t", "x" * 81])
async def test_rename_conversation_rejects_invalid_title(
    store: SQLiteConversationStore, fake_provider: FakeProvider, bad_title: str
) -> None:
    fake_provider.push(chunks_handler("A1"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")
    conversation = service.conversation
    assert conversation is not None

    with pytest.raises(InvalidInputError):
        service.rename_conversation(conversation.id, bad_title)

    assert store.get_conversation(conversation.id).title == "First"  # type: ignore[union-attr]


async def test_rename_missing_conversation_raises(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    service = make_service(store, fake_provider)
    with pytest.raises(ConversationNotFoundError):
        service.rename_conversation(999, "Nope")


async def test_delete_conversation_clears_active_only_when_matching(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    service = make_service(store, fake_provider)
    await collect_turn(service, "First")
    first = service.conversation
    assert first is not None
    service.start_new()
    await collect_turn(service, "Second")
    second = service.conversation
    assert second is not None

    service.delete_conversation(first.id)
    assert store.get_conversation(first.id) is None
    assert service.conversation is not None
    assert service.conversation.id == second.id
    assert service.messages == [
        ChatMessage(Role.USER, "Second"),
        ChatMessage(Role.ASSISTANT, "A2"),
    ]

    service.delete_conversation(second.id)
    assert store.get_conversation(second.id) is None
    assert service.conversation is None
    assert service.messages == []
    assert service.message_records == []

    with pytest.raises(ConversationNotFoundError):
        service.delete_conversation(second.id)


async def test_conversation_switching_is_blocked_while_streaming(
    store: SQLiteConversationStore,
) -> None:
    chunk_yielded = asyncio.Event()
    release = asyncio.Event()

    async def handler(messages: list[ChatMessage], model: str) -> AsyncIterator[StreamEvent]:
        yield TextDelta("Partial")
        chunk_yielded.set()
        await release.wait()
        yield StreamComplete()

    provider = FakeProvider(handler)
    service = make_service(store, provider)

    async def consume() -> None:
        async for _ in service.stream_reply("Hello"):
            pass

    task = asyncio.create_task(consume())
    await asyncio.wait_for(chunk_yielded.wait(), timeout=2.0)
    assert service.is_streaming is True

    with pytest.raises(InvalidInputError):
        service.start_new()
    with pytest.raises(InvalidInputError):
        service.load_conversation(1)
    with pytest.raises(InvalidInputError):
        service.clear_current()
    with pytest.raises(InvalidInputError):
        service.delete_conversation(1)
    with pytest.raises(InvalidInputError):
        service.resume_latest()
    with pytest.raises(InvalidInputError):
        async for _ in service.stream_reply("Second"):
            pass

    release.set()
    await task
    assert service.is_streaming is False


def test_provider_capabilities_default_to_no_reasoning() -> None:
    from larpy.providers.base import ProviderCapabilities

    capabilities = ProviderCapabilities()
    assert capabilities.supports_reasoning is False


async def test_image_message_is_multimodal_persisted_and_retry_is_idempotent(
    store: SQLiteConversationStore, tmp_path: Path
) -> None:
    provider = FakeProvider(supports_vision=True)
    provider.push(chunks_handler("Partial", error=ProviderConnectionError("connection dropped")))
    provider.push(chunks_handler("Vision reply"))
    provider.push(chunks_handler("Follow-up reply"))
    service = make_service(store, provider)
    extraction_id, image_bytes, source = create_image_extraction(store, tmp_path)
    question = "Explain this screenshot."
    expected_data_url = "data:image/png;base64," + base64.b64encode(image_bytes).decode("ascii")

    with pytest.raises(ProviderConnectionError, match="connection dropped"):
        _ = [chunk async for chunk in service.stream_reply(question, source=source)]

    conversation = service.conversation
    assert conversation is not None
    persisted_after_failure = store.get_messages(conversation.id)
    assert len(persisted_after_failure) == 1
    assert persisted_after_failure[0].role is Role.USER
    assert persisted_after_failure[0].source == source
    linked = store.get_extraction(extraction_id)
    assert linked is not None
    assert linked.conversation_id == conversation.id
    assert linked.message_id == persisted_after_failure[0].id

    chunks = [chunk async for chunk in service.stream_reply(question, source=source)]
    assert chunks == ["Vision reply"]
    persisted_after_retry = store.get_messages(conversation.id)
    assert [message.role for message in persisted_after_retry] == [Role.USER, Role.ASSISTANT]
    assert persisted_after_retry[0].content == question

    retry_message = provider.requests[1].messages[-1]
    assert retry_message.image_data_url == expected_data_url
    wire_content = retry_message.to_wire()["content"]
    assert isinstance(wire_content, list)
    assert wire_content[0] == {"type": "text", "text": question}
    assert wire_content[1] == {
        "type": "image_url",
        "image_url": {"url": expected_data_url},
    }

    _ = [chunk async for chunk in service.stream_reply("What else can you see?")]
    follow_up_image = next(
        message
        for message in provider.requests[2].messages
        if message.image_data_url is not None
    )
    assert follow_up_image.role is Role.USER
    assert follow_up_image.image_data_url == expected_data_url


async def test_image_message_is_rejected_by_text_only_provider_without_persisting(
    store: SQLiteConversationStore, tmp_path: Path, fake_provider: FakeProvider
) -> None:
    service = make_service(store, fake_provider)
    _extraction_id, _image_bytes, source = create_image_extraction(store, tmp_path)

    with pytest.raises(ProviderResponseError, match="does not support image input"):
        _ = [chunk async for chunk in service.stream_reply("Describe this.", source=source)]

    assert service.conversation is None
    assert fake_provider.requests == []
    assert store.list_conversations() == []
