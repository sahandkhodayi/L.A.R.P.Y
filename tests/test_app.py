"""Textual UI tests driven through Textual's Pilot."""

from __future__ import annotations

import asyncio
import time
from collections.abc import AsyncIterator, Callable

import pytest
from textual.containers import VerticalScroll
from textual.pilot import Pilot
from textual.widgets import Input, Markdown, Static

from larpy.conversation.service import ConversationService
from larpy.errors import ProviderConnectionError, StorageError
from larpy.models import ChatMessage, Role, StreamComplete, StreamEvent, TextDelta
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.app import IDLE_STATUS, LarpyApp
from tests.conftest import FakeProvider, StreamHandler, chunks_handler

TEST_MODEL = "test/model"
SYSTEM_PROMPT = "Test system prompt."

ChatEntry = tuple[str, str]


def build_service(
    store: SQLiteConversationStore,
    provider: FakeProvider,
    *,
    model: str = TEST_MODEL,
) -> ConversationService:
    return ConversationService(
        store=store,
        provider=provider,
        model=model,
        system_prompt=SYSTEM_PROMPT,
    )


async def collect_turn(service: ConversationService, text: str) -> list[str]:
    return [chunk async for chunk in service.stream_reply(text)]


def chat_entries(app: LarpyApp) -> list[ChatEntry]:
    entries: list[ChatEntry] = []
    log = app.query_one("#chat-log", VerticalScroll)
    for child in log.children:
        if "user-message" in child.classes:
            statics = [sub for sub in child.children if isinstance(sub, Static)]
            entries.append(("user", str(statics[-1].content)))
        elif "assistant-message" in child.classes:
            markdown = child.query_one(Markdown)
            entries.append(("assistant", str(markdown.source)))
    return entries


def notice_texts(app: LarpyApp) -> list[str]:
    return [str(widget.content) for widget in app.query(".notice")]


def error_notices(app: LarpyApp) -> list[str]:
    return [str(widget.content) for widget in app.query(".notice.error")]


def title_text(app: LarpyApp) -> str:
    return str(app.query_one("#title-bar", Static).content)


def status_text(app: LarpyApp) -> str:
    return str(app.query_one("#status-bar", Static).content)


async def wait_for(
    pilot: Pilot[None], predicate: Callable[[], bool], *, max_wait: float = 5.0
) -> None:
    deadline = time.monotonic() + max_wait
    while not predicate():
        if time.monotonic() > deadline:
            raise AssertionError("Timed out waiting for the expected UI state")
        await pilot.pause(0.01)


async def submit(pilot: Pilot[None], app: LarpyApp, text: str) -> None:
    prompt = app.query_one("#prompt", Input)
    prompt.value = text
    await pilot.press("enter")
    await pilot.pause()


async def wait_idle(pilot: Pilot[None], app: LarpyApp) -> None:
    await pilot.pause()
    await wait_for(pilot, lambda: not app.is_streaming)


def gated_handler(
    before: tuple[str, ...],
    gate: asyncio.Event,
    after: tuple[str, ...] = (),
) -> StreamHandler:
    async def handler(messages: list[ChatMessage], model: str) -> AsyncIterator[StreamEvent]:
        for chunk in before:
            yield TextDelta(chunk)
        await gate.wait()
        for chunk in after:
            yield TextDelta(chunk)
        yield StreamComplete(finish_reason="stop")

    return handler


async def test_mount_shows_title_status_and_focus(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        assert TEST_MODEL in title_text(app)
        assert "new conversation" in title_text(app)
        assert status_text(app) == IDLE_STATUS
        assert app.focused is app.query_one("#prompt", Input)
        assert chat_entries(app) == []
        assert notice_texts(app) == []


async def test_resumed_conversation_is_rendered_on_mount(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Stored reply"))
    seed_service = build_service(store, fake_provider)
    await collect_turn(seed_service, "Stored question")

    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        assert chat_entries(app) == [
            ("user", "Stored question"),
            ("assistant", "Stored reply"),
        ]
        assert "conversation #1" in title_text(app)
        assert len(fake_provider.requests) == 1


async def test_streaming_message_is_persisted_and_rendered(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Hello", " **world**"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hi there")
        await wait_idle(pilot, app)

        assert chat_entries(app) == [
            ("user", "Hi there"),
            ("assistant", "Hello **world**"),
        ]
        assert "conversation #1" in title_text(app)
        assert status_text(app) == IDLE_STATUS
        prompt = app.query_one("#prompt", Input)
        assert prompt.disabled is False
        assert prompt.value == ""
        assert app.focused is prompt
        assert error_notices(app) == []
        assert service.conversation is not None
        stored = store.get_messages(service.conversation.id)
        assert [(message.role.value, message.content) for message in stored] == [
            ("user", "Hi there"),
            ("assistant", "Hello **world**"),
        ]
        assert fake_provider.requests[0].model == TEST_MODEL
        assert fake_provider.requests[0].messages == [
            ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
            ChatMessage(Role.USER, "Hi there"),
        ]
        assistant_bubble = next(
            child
            for child in app.query_one("#chat-log", VerticalScroll).children
            if "assistant-message" in child.classes
        )
        assert assistant_bubble.query_one(Markdown)._open_links is False  # type: ignore[attr-defined]


async def test_streaming_is_visible_and_input_disabled_while_waiting(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    gate = asyncio.Event()
    fake_provider.push(gated_handler(("Part",), gate, ("ial reply",)))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hi")
        await wait_for(pilot, lambda: chat_entries(app) == [("user", "Hi"), ("assistant", "Part")])

        prompt = app.query_one("#prompt", Input)
        assert app.is_streaming is True
        assert prompt.disabled is True
        assert "Streaming" in status_text(app)
        assert "Esc" in status_text(app)
        assert error_notices(app) == []
        assert notice_texts(app) == []

        gate.set()
        await wait_idle(pilot, app)

        assert chat_entries(app) == [
            ("user", "Hi"),
            ("assistant", "Partial reply"),
        ]
        assert prompt.disabled is False
        assert app.focused is prompt
        assert service.conversation is not None
        assert [m.content for m in store.get_messages(service.conversation.id)] == [
            "Hi",
            "Partial reply",
        ]


async def test_many_fast_chunks_are_fully_rendered_and_saved(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    chunks = [f"tok{i} " for i in range(80)]
    fake_provider.push(chunks_handler(*chunks))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Stream a lot")
        await wait_idle(pilot, app)

        expected = "".join(chunks).strip()
        entries = chat_entries(app)
        assert entries[0] == ("user", "Stream a lot")
        assert entries[1][1].strip() == expected
        assert service.conversation is not None
        stored = store.get_messages(service.conversation.id)
        assert stored[-1].content == "".join(chunks)


async def test_empty_input_is_ignored(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "   ")
        await pilot.pause()

        assert chat_entries(app) == []
        assert notice_texts(app) == []
        assert fake_provider.requests == []
        assert store.list_conversations() == []
        assert status_text(app) == IDLE_STATUS


async def test_help_command_lists_commands_and_is_not_persisted(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "/help")
        await pilot.pause()

        assert len(notice_texts(app)) == 1
        help_text = notice_texts(app)[0]
        for command in ("/help", "/new", "/clear", "/history", "/model", "/exit"):
            assert command in help_text
        assert error_notices(app) == []
        assert chat_entries(app) == []
        assert fake_provider.requests == []
        assert store.list_conversations() == []
        assert app.focused is app.query_one("#prompt", Input)


async def test_unknown_command_shows_error_without_calling_provider(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "/bogus arg")
        await pilot.pause()
        await submit(pilot, app, "/")
        await pilot.pause()

        errors = error_notices(app)
        assert len(errors) == 2
        assert "Unknown command: /bogus" in errors[0]
        assert "/help" in errors[0]
        assert "Unknown command: /" in errors[1]
        assert fake_provider.requests == []


async def test_new_command_clears_view_but_keeps_history(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First question")
        await wait_idle(pilot, app)
        assert service.conversation is not None
        first_id = service.conversation.id

        await submit(pilot, app, "/new")
        await pilot.pause()

        assert chat_entries(app) == []
        assert notice_texts(app)[-1] == "Started a new conversation."
        assert "new conversation" in title_text(app)
        assert [summary.conversation.id for summary in service.history()] == [first_id]

        await submit(pilot, app, "Second question")
        await wait_idle(pilot, app)

        assert chat_entries(app) == [
            ("user", "Second question"),
            ("assistant", "A2"),
        ]
        assert "conversation #2" in title_text(app)
        assert service.conversation is not None
        assert service.conversation.id != first_id

        await submit(pilot, app, "/history")
        await pilot.pause()
        listing = notice_texts(app)[-1]
        assert "Recent conversations:" in listing
        assert f"#{first_id}" in listing
        assert "First question" in listing
        assert "#2" in listing
        assert "Second question" in listing
        assert "Second question (current)" in listing
        assert "First question (current)" not in listing


async def test_clear_command_deletes_current_conversation(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First question")
        await wait_idle(pilot, app)
        assert service.conversation is not None
        conversation_id = service.conversation.id

        await submit(pilot, app, "/clear")
        await pilot.pause()

        assert chat_entries(app) == []
        assert notice_texts(app)[-1] == "Cleared the current conversation."
        assert "new conversation" in title_text(app)
        assert service.conversation is None
        assert store.list_conversations() == []
        assert store.get_conversation(conversation_id) is None
        assert store.get_messages(conversation_id) == []

        await submit(pilot, app, "/history")
        await pilot.pause()
        assert notice_texts(app)[-1] == "No saved conversations yet."


async def test_history_lists_and_loads_conversation_by_id(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    fake_provider.push(chunks_handler("A3"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First question")
        await wait_idle(pilot, app)
        await submit(pilot, app, "/new")
        await pilot.pause()
        await submit(pilot, app, "Second question")
        await wait_idle(pilot, app)

        await submit(pilot, app, "/history 1")
        await pilot.pause()

        assert "conversation #1" in title_text(app)
        assert chat_entries(app) == [
            ("user", "First question"),
            ("assistant", "A1"),
        ]
        assert notice_texts(app)[-1] == "Loaded conversation #1."
        assert service.conversation is not None
        assert service.conversation.id == 1

        await submit(pilot, app, "Follow up")
        await wait_idle(pilot, app)
        assert chat_entries(app) == [
            ("user", "First question"),
            ("assistant", "A1"),
            ("user", "Follow up"),
            ("assistant", "A3"),
        ]
        assert "conversation #1" in title_text(app)
        assert [m.content for m in fake_provider.requests[2].messages] == [
            SYSTEM_PROMPT,
            "First question",
            "A1",
            "Follow up",
        ]
        assert [m.content for m in store.get_messages(1)] == [
            "First question",
            "A1",
            "Follow up",
            "A3",
        ]

        await submit(pilot, app, "/history 2")
        await pilot.pause()
        assert chat_entries(app) == [
            ("user", "Second question"),
            ("assistant", "A2"),
        ]


@pytest.mark.parametrize("argument", ["abc", "0", "-3", "1.5"])
async def test_history_with_invalid_id_shows_usage_error(
    store: SQLiteConversationStore, fake_provider: FakeProvider, argument: str
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, f"/history {argument}")
        await pilot.pause()

        errors = error_notices(app)
        assert len(errors) == 1
        assert "Usage: /history" in errors[0]
        assert fake_provider.requests == []


async def test_history_with_missing_id_shows_error_and_keeps_app_usable(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A1"))
    fake_provider.push(chunks_handler("A2"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First")
        await wait_idle(pilot, app)

        await submit(pilot, app, "/history 999")
        await pilot.pause()

        errors = error_notices(app)
        assert len(errors) == 1
        assert "Conversation #999 was not found." in errors[0]
        assert chat_entries(app) == [("user", "First"), ("assistant", "A1")]
        assert service.conversation is not None
        assert service.conversation.id == 1

        await submit(pilot, app, "Second")
        await wait_idle(pilot, app)
        assert chat_entries(app)[-2:] == [("user", "Second"), ("assistant", "A2")]


async def test_model_command_shows_and_switches_model(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("ok"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "/model")
        await pilot.pause()

        info = notice_texts(app)[-1]
        assert "Provider: fake" in info
        assert f"Model: {TEST_MODEL}" in info
        assert "Capabilities: streaming, text-only" in info
        assert "text-only" in info

        await submit(pilot, app, "/model other/model-v2")
        await pilot.pause()
        assert notice_texts(app)[-1] == "Model switched to other/model-v2 for this session."
        assert "other/model-v2" in title_text(app)
        assert service.model == "other/model-v2"

        await submit(pilot, app, "Hello")
        await wait_idle(pilot, app)
        assert fake_provider.requests[0].model == "other/model-v2"

        await submit(pilot, app, "/model bad model with spaces")
        await pilot.pause()
        errors = error_notices(app)
        assert len(errors) == 1
        assert "must not contain whitespace" in errors[0]
        assert service.model == "other/model-v2"
        assert "other/model-v2" in title_text(app)

        await submit(pilot, app, "/model")
        await pilot.pause()
        assert "Model: other/model-v2" in notice_texts(app)[-1]


async def test_user_text_and_history_titles_are_not_interpreted_as_markup(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Reply"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    raw_user_text = "[bold red]not markup[/bold red] [unclosed"
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, raw_user_text)
        await wait_idle(pilot, app)
        assert chat_entries(app)[0] == ("user", raw_user_text)

        await submit(pilot, app, "/history")
        await pilot.pause()
        listing = notice_texts(app)[-1]
        assert raw_user_text in listing


async def test_history_with_overlarge_or_malformed_id_is_handled(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "/history 99999999999999999999999999")
        await pilot.pause()
        errors = error_notices(app)
        assert len(errors) == 1
        assert "was not found" in errors[0]
        assert fake_provider.requests == []

        await submit(pilot, app, "/history " + "9" * 5000)
        await pilot.pause()
        errors = error_notices(app)
        assert len(errors) == 2
        assert "Usage: /history" in errors[1]
        assert status_text(app) == IDLE_STATUS
        assert app.focused is app.query_one("#prompt", Input)


async def test_terminal_escapes_are_sanitized_when_rendered(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Safe ", "\x1b]52;c;c2VjcmV0\x07", " reply\x1b[2J"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    raw_user = "hello \x1b[31mred\x1b]0;title\x07"
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, raw_user)
        await wait_idle(pilot, app)

        entries = chat_entries(app)
        assert entries == [
            ("user", "hello [31mred]0;title"),
            ("assistant", "Safe ]52;c;c2VjcmV0 reply[2J"),
        ]
        for _, text in entries:
            assert "\x1b" not in text
            assert "\x07" not in text

        # Raw message data is preserved locally; only display is sanitized.
        assert service.conversation is not None
        stored = store.get_messages(service.conversation.id)
        assert stored[0].content == raw_user
        assert "\x1b" in stored[1].content

        await submit(pilot, app, "/history")
        await pilot.pause()
        listing = notice_texts(app)[-1]
        assert "hello [31mred]0;title" in listing
        assert "\x1b" not in listing
        assert "\x07" not in listing


async def test_shutting_down_app_during_stream_cancels_provider_stream(
    store: SQLiteConversationStore,
) -> None:
    gate = asyncio.Event()
    handler_closed = False

    async def handler(messages: list[ChatMessage], model: str) -> AsyncIterator[StreamEvent]:
        nonlocal handler_closed
        try:
            yield TextDelta("Partial")
            await gate.wait()
            yield StreamComplete(finish_reason="stop")
        finally:
            handler_closed = True

    provider = FakeProvider(handler)
    service = build_service(store, provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hello")
        await wait_for(
            pilot,
            lambda: chat_entries(app) == [("user", "Hello"), ("assistant", "Partial")],
        )
        assert handler_closed is False

    assert handler_closed is True
    assert service.conversation is not None
    assert [m.content for m in store.get_messages(service.conversation.id)] == ["Hello"]
    gate.set()


async def test_provider_error_shows_message_and_allows_retry(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler(error=ProviderConnectionError("Network down")))
    fake_provider.push(chunks_handler("Recovered"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hi")
        await wait_idle(pilot, app)

        errors = error_notices(app)
        assert len(errors) == 1
        assert "Error: Network down" in errors[0]
        assert "not saved" not in errors[0]
        assert chat_entries(app) == [("user", "Hi")]
        assert status_text(app) == IDLE_STATUS
        prompt = app.query_one("#prompt", Input)
        assert prompt.disabled is False
        assert app.focused is prompt

        await submit(pilot, app, "Again")
        await wait_idle(pilot, app)

        assert chat_entries(app) == [
            ("user", "Hi"),
            ("user", "Again"),
            ("assistant", "Recovered"),
        ]
        assert service.conversation is not None
        assert [m.content for m in store.get_messages(service.conversation.id)] == [
            "Hi",
            "Again",
            "Recovered",
        ]
        assert error_notices(app) == ["Error: Network down"]


async def test_provider_error_after_partial_reply_keeps_partial_visible_but_unsaved(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("Partial ", error=ProviderConnectionError("dropped")))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hi")
        await wait_idle(pilot, app)

        assert chat_entries(app) == [
            ("user", "Hi"),
            ("assistant", "Partial "),
        ]
        errors = error_notices(app)
        assert len(errors) == 1
        assert "Error: dropped" in errors[0]
        assert "The reply was not saved." in errors[0]
        assert service.conversation is not None
        assert [m.content for m in store.get_messages(service.conversation.id)] == ["Hi"]
        assert app.query_one("#prompt", Input).disabled is False


async def test_escape_cancels_stream_after_partial_reply(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    gate = asyncio.Event()
    fake_provider.push(gated_handler(("Partial",), gate, (" unfinished",)))
    fake_provider.push(chunks_handler("Fresh reply"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First")
        await wait_for(
            pilot, lambda: chat_entries(app) == [("user", "First"), ("assistant", "Partial")]
        )

        await pilot.press("escape")
        await wait_idle(pilot, app)

        errors = error_notices(app)
        assert len(errors) == 1
        assert "cancelled" in errors[0].lower()
        assert "partial reply was not saved" in errors[0]
        assert chat_entries(app) == [("user", "First"), ("assistant", "Partial")]
        assert status_text(app) == IDLE_STATUS
        prompt = app.query_one("#prompt", Input)
        assert prompt.disabled is False
        assert app.focused is prompt
        assert service.conversation is not None
        assert [m.content for m in store.get_messages(service.conversation.id)] == ["First"]

        await submit(pilot, app, "Second")
        await wait_idle(pilot, app)
        assert fake_provider.requests[1].messages == [
            ChatMessage(Role.SYSTEM, SYSTEM_PROMPT),
            ChatMessage(Role.USER, "First"),
            ChatMessage(Role.USER, "Second"),
        ]
        assert [m.content for m in store.get_messages(service.conversation.id)] == [
            "First",
            "Second",
            "Fresh reply",
        ]
        gate.set()


async def test_escape_cancels_stream_before_first_chunk(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    gate = asyncio.Event()
    fake_provider.push(gated_handler((), gate, ("never shown",)))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First")
        await pilot.pause()
        assert app.is_streaming is True

        await pilot.press("escape")
        await wait_idle(pilot, app)

        assert chat_entries(app) == [("user", "First")]
        assert notice_texts(app) == ["Generation cancelled."]
        assert error_notices(app) == []
        assert service.conversation is not None
        assert [m.content for m in store.get_messages(service.conversation.id)] == ["First"]
        assert status_text(app) == IDLE_STATUS
        gate.set()


async def test_escape_while_idle_does_nothing(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await pilot.press("escape")
        await pilot.pause()

        assert status_text(app) == IDLE_STATUS
        assert notice_texts(app) == []
        assert app.is_streaming is False


@pytest.mark.parametrize("command", ["/exit", "/quit"])
async def test_exit_command_exits_the_app(
    store: SQLiteConversationStore, fake_provider: FakeProvider, command: str
) -> None:
    app = LarpyApp(build_service(store, fake_provider))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, command)
        await pilot.pause()
        assert app._exit is True
        assert app.return_code == 0


async def test_terminal_escape_sequences_split_across_chunks_are_never_rendered(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    fake_provider.push(chunks_handler("A", "\x1b", "]52;c;c2VjcmV0", "\x07", "B", "\x9b", "31mC"))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hello")
        await wait_idle(pilot, app)

        entries = chat_entries(app)
        assert entries == [
            ("user", "Hello"),
            ("assistant", "A]52;c;c2VjcmV0B31mC"),
        ]
        for _, text in entries:
            assert all(ord(ch) >= 32 or ch in "\n\t" for ch in text)
            assert "\x9b" not in text
            assert "\x07" not in text

        assert service.conversation is not None
        conversation_id = service.conversation.id
        assert [m.content for m in store.get_messages(conversation_id)] == [
            "Hello",
            "A\x1b]52;c;c2VjcmV0\x07B\x9b31mC",
        ]

        await submit(pilot, app, "/new")
        await pilot.pause()
        await submit(pilot, app, f"/history {conversation_id}")
        await pilot.pause()
        assert chat_entries(app) == entries


async def test_malicious_markdown_and_links_are_never_opened(
    store: SQLiteConversationStore,
    fake_provider: FakeProvider,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    malicious_markdown = (
        "[click](https://evil.example/phish) "
        "[js](javascript:alert(1)) "
        "![tracker](https://evil.example/pixel.png) "
        "<script>alert('x')</script> "
        "[reference][1]\n\n"
        "[1]: https://evil.example/ref"
    )
    fake_provider.push(chunks_handler(malicious_markdown))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    opened: list[str] = []
    monkeypatch.setattr(app, "open_url", lambda url: opened.append(url))
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "Hello")
        await wait_idle(pilot, app)

        entries = chat_entries(app)
        assert entries[1] == ("assistant", malicious_markdown)
        assistant_bubble = next(
            child
            for child in app.query_one("#chat-log", VerticalScroll).children
            if "assistant-message" in child.classes
        )
        markdown = assistant_bubble.query_one(Markdown)
        assert markdown._open_links is False  # type: ignore[attr-defined]
        markdown.on_markdown_link_clicked(
            Markdown.LinkClicked(markdown, "https://evil.example/phish")
        )
        markdown.on_markdown_link_clicked(Markdown.LinkClicked(markdown, "javascript:alert(1)"))
        await pilot.pause()
        assert opened == []
        assert error_notices(app) == []


async def test_repeated_escape_during_stream_is_safe(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    gate = asyncio.Event()
    fake_provider.push(gated_handler(("Partial",), gate, (" never",)))
    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        await submit(pilot, app, "First")
        await wait_for(
            pilot,
            lambda: chat_entries(app) == [("user", "First"), ("assistant", "Partial")],
        )
        await pilot.press("escape")
        await pilot.press("escape")
        await wait_idle(pilot, app)
        await pilot.pause()

        errors = error_notices(app)
        assert len(errors) == 1
        assert "cancelled" in errors[0].lower()
        assert status_text(app) == IDLE_STATUS
        assert app.query_one("#prompt", Input).disabled is False
        gate.set()


async def test_long_conversation_is_rendered_on_resume(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    conversation = store.create_conversation("Long conversation")
    for index in range(40):
        role = Role.USER if index % 2 == 0 else Role.ASSISTANT
        store.add_message(conversation.id, role, f"message {index}")

    service = build_service(store, fake_provider)
    app = LarpyApp(service)
    async with app.run_test(size=(100, 40)) as pilot:
        await pilot.pause()
        entries = chat_entries(app)
        assert len(entries) == 40
        assert entries[0] == ("user", "message 0")
        assert entries[-1] == ("assistant", "message 39")
        assert "conversation #1" in title_text(app)

        await submit(pilot, app, "Final question")
        await wait_idle(pilot, app)

        request = fake_provider.requests[0]
        assert len(request.messages) == 1 + 40 + 1
        assert request.messages[0].role is Role.SYSTEM
        assert request.messages[-1] == ChatMessage(Role.USER, "Final question")
        assert len(store.get_messages(conversation.id)) == 42


class StartupFailingStore:
    """Store double whose history lookup fails on startup."""

    def __init__(self, inner: SQLiteConversationStore) -> None:
        self._inner = inner

    def get_latest_conversation(self) -> None:
        raise StorageError("history database unavailable")

    def __getattr__(self, name: str) -> object:
        return getattr(self._inner, name)


async def test_startup_storage_error_is_shown_in_ui(
    store: SQLiteConversationStore, fake_provider: FakeProvider
) -> None:
    broken_store = StartupFailingStore(store)
    service = ConversationService(
        store=broken_store,  # type: ignore[arg-type]
        provider=fake_provider,
        model=TEST_MODEL,
        system_prompt=SYSTEM_PROMPT,
    )
    app = LarpyApp(service)
    async with app.run_test(size=(100, 30)) as pilot:
        await pilot.pause()
        errors = error_notices(app)
        assert len(errors) == 1
        assert "could not load conversation history" in errors[0]
        assert "history database unavailable" in errors[0]
        assert status_text(app) == IDLE_STATUS
        assert app.focused is app.query_one("#prompt", Input)
