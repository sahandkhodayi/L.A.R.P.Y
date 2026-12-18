"""Textual terminal interface for L.A.R.P.Y."""

from __future__ import annotations

import asyncio
import contextlib
from collections.abc import Sequence

from textual.app import App, ComposeResult
from textual.binding import Binding
from textual.containers import Vertical, VerticalScroll
from textual.widgets import Input, Markdown, Static
from textual.widgets.markdown import MarkdownStream
from textual.worker import Worker

from larpy.conversation.service import ConversationService
from larpy.errors import InvalidInputError, LarpyError
from larpy.models import ChatMessage, Role
from larpy.ui.commands import HELP_TEXT, ChatInput, SlashCommand, parse_input
from larpy.ui.text import sanitize_terminal_text

IDLE_STATUS = "Ready  |  /help for commands"
STREAMING_STATUS = "Streaming... (Esc to cancel)"


def _make_user_message(content: str) -> Vertical:
    return Vertical(
        Static("You", classes="message-label user-label"),
        Static(
            sanitize_terminal_text(content),
            markup=False,
            classes="message-body user-body",
        ),
        classes="message user-message",
    )


def _make_assistant_message(content: str) -> tuple[Vertical, Markdown]:
    # Links from untrusted model output are rendered but never opened automatically.
    body = Markdown(
        sanitize_terminal_text(content),
        classes="message-body assistant-body",
        open_links=False,
    )
    container = Vertical(
        Static("L.A.R.P.Y.", classes="message-label assistant-label"),
        body,
        classes="message assistant-message",
    )
    return container, body


class LarpyApp(App[None]):
    """Terminal chat interface backed by a ``ConversationService``."""

    CSS = """
    Screen {
        layout: vertical;
        background: $surface;
    }

    #title-bar {
        height: 1;
        padding: 0 1;
        background: $primary;
        color: $text;
        text-style: bold;
    }

    #chat-log {
        height: 1fr;
        padding: 1 2 0 2;
        background: $surface;
    }

    .message {
        height: auto;
        margin-bottom: 1;
    }

    .message-label {
        height: 1;
        text-style: bold;
    }

    .user-label {
        color: $accent;
    }

    .assistant-label {
        color: $success;
    }

    .message-body {
        height: auto;
        margin: 0;
        padding: 0 0 0 1;
        background: $surface;
    }

    .notice {
        height: auto;
        margin-bottom: 1;
        padding: 0 1;
        color: $text-muted;
    }

    .notice.error {
        color: $error;
        text-style: bold;
    }

    #status-bar {
        height: 1;
        padding: 0 1;
        background: $boost;
        color: $text-muted;
    }

    #prompt {
        height: 3;
        margin: 0 1;
    }
    """

    BINDINGS = [
        Binding("escape", "cancel_stream", "Cancel streaming", show=False),
    ]

    def __init__(self, service: ConversationService) -> None:
        super().__init__()
        self._service = service
        self._stream_worker: Worker[None] | None = None
        self._streaming = False
        self._exiting = False

    @property
    def service(self) -> ConversationService:
        return self._service

    @property
    def is_streaming(self) -> bool:
        return self._streaming

    def compose(self) -> ComposeResult:
        yield Static("", id="title-bar", markup=False)
        yield VerticalScroll(id="chat-log")
        yield Static("", id="status-bar", markup=False)
        yield Input(
            placeholder="Message L.A.R.P.Y. or type /help",
            id="prompt",
        )

    async def on_mount(self) -> None:
        self._set_status(IDLE_STATUS)
        try:
            messages = self._service.resume_latest()
        except LarpyError as exc:
            messages = []
            await self._add_notice(f"Error: could not load conversation history: {exc}", error=True)
        self._update_title()
        if messages:
            await self._render_conversation(messages)
        self.query_one("#prompt", Input).focus()

    async def on_input_submitted(self, event: Input.Submitted) -> None:
        event.stop()
        prompt = event.input
        raw = prompt.value
        prompt.value = ""
        parsed = parse_input(raw)
        if parsed is None or self._streaming or self._exiting:
            return
        try:
            if isinstance(parsed, SlashCommand):
                await self._handle_command(parsed)
            elif isinstance(parsed, ChatInput):
                await self._submit_chat(parsed.text)
        except LarpyError as exc:
            await self._add_notice(f"Error: {exc}", error=True)
        if not self._exiting and not self._streaming:
            prompt.focus()

    async def _submit_chat(self, text: str) -> None:
        self._set_streaming(True)
        log = self.query_one("#chat-log", VerticalScroll)
        await log.mount(_make_user_message(text))
        self._scroll_to_bottom()
        self._stream_worker = self.run_worker(
            self._stream_exchange(text),
            group="stream",
            exclusive=True,
        )

    async def _stream_exchange(self, text: str) -> None:
        log = self.query_one("#chat-log", VerticalScroll)
        markdown_stream: MarkdownStream | None = None
        received_any = False
        reply_saved = False
        try:
            async for delta in self._service.stream_reply(text):
                clean_delta = sanitize_terminal_text(delta)
                if not clean_delta:
                    continue
                if markdown_stream is None:
                    container, body = _make_assistant_message("")
                    await log.mount(container)
                    markdown_stream = Markdown.get_stream(body)
                received_any = True
                await markdown_stream.write(clean_delta)
                self._scroll_to_bottom()
            # The service persists the assistant message before the generator finishes.
            reply_saved = True
            if markdown_stream is not None:
                await markdown_stream.stop()
                markdown_stream = None
        except asyncio.CancelledError:
            if markdown_stream is not None:
                with contextlib.suppress(Exception):
                    await markdown_stream.stop()
                markdown_stream = None
            if not reply_saved:
                if received_any:
                    await self._add_notice(
                        "Generation cancelled. The partial reply was not saved.", error=True
                    )
                else:
                    await self._add_notice("Generation cancelled.")
            raise
        except LarpyError as exc:
            if markdown_stream is not None:
                with contextlib.suppress(Exception):
                    await markdown_stream.stop()
                markdown_stream = None
            suffix = " The reply was not saved." if received_any else ""
            await self._add_notice(f"Error: {exc}{suffix}", error=True)
        finally:
            if not self._exiting and self.is_running:
                self._set_streaming(False)
                self._update_title()

    def action_cancel_stream(self) -> None:
        if self._streaming and self._stream_worker is not None:
            self._stream_worker.cancel()
            self._set_status("Cancelling...")

    async def _handle_command(self, command: SlashCommand) -> None:
        name = command.name
        if name == "help":
            await self._add_notice(HELP_TEXT)
        elif name == "new":
            self._service.start_new()
            await self._clear_chat_log()
            self._update_title()
            await self._add_notice("Started a new conversation.")
        elif name == "clear":
            self._service.clear_current()
            await self._clear_chat_log()
            self._update_title()
            await self._add_notice("Cleared the current conversation.")
        elif name == "history":
            await self._handle_history(command.argument)
        elif name == "model":
            await self._handle_model(command.argument)
        elif name == "exit":
            self._exit_app()
        else:
            display = f"/{name}" if name else "/"
            await self._add_notice(
                f"Unknown command: {display}. Type /help to see available commands.",
                error=True,
            )

    async def _handle_history(self, argument: str) -> None:
        if argument:
            try:
                conversation_id = int(argument)
            except ValueError:
                conversation_id = 0
            if conversation_id <= 0:
                await self._add_notice(
                    "Usage: /history [conversation-id], where the id is a positive integer.",
                    error=True,
                )
                return
            messages = self._service.load_conversation(conversation_id)
            await self._render_conversation(messages)
            self._update_title()
            await self._add_notice(f"Loaded conversation #{conversation_id}.")
            return

        summaries = self._service.history()
        if not summaries:
            await self._add_notice("No saved conversations yet.")
            return
        current = self._service.conversation
        lines = ["Recent conversations:"]
        for summary in summaries:
            conversation = summary.conversation
            marker = " (current)" if current is not None and current.id == conversation.id else ""
            updated = conversation.updated_at.astimezone().strftime("%Y-%m-%d %H:%M")
            lines.append(
                f"  #{conversation.id}  {updated}  [{summary.message_count} messages]  "
                f"{conversation.title}{marker}"
            )
        lines.append("Use /history <id> to load a conversation.")
        await self._add_notice("\n".join(lines))

    async def _handle_model(self, argument: str) -> None:
        if argument:
            try:
                model = self._service.set_model(argument)
            except InvalidInputError as exc:
                await self._add_notice(f"Error: {exc}", error=True)
                return
            self._update_title()
            await self._add_notice(f"Model switched to {model} for this session.")
            return
        capabilities = self._service.capabilities
        streaming = "streaming" if capabilities.supports_streaming else "non-streaming"
        vision = "vision-capable" if capabilities.supports_vision else "text-only"
        lines = [
            f"Provider: {self._service.provider_name}",
            f"Model: {self._service.model}",
            f"Capabilities: {streaming}, {vision}",
            "Use /model <model-id> to switch models for this session.",
        ]
        await self._add_notice("\n".join(lines))

    def _exit_app(self) -> None:
        self._exiting = True
        if self._stream_worker is not None:
            self._stream_worker.cancel()
        self.exit()

    async def _render_conversation(self, messages: Sequence[ChatMessage]) -> None:
        log = self.query_one("#chat-log", VerticalScroll)
        await log.remove_children()
        for message in messages:
            if message.role is Role.USER:
                await log.mount(_make_user_message(message.content))
            elif message.role is Role.ASSISTANT:
                container, _ = _make_assistant_message(message.content)
                await log.mount(container)
        self._scroll_to_bottom()

    async def _clear_chat_log(self) -> None:
        log = self.query_one("#chat-log", VerticalScroll)
        await log.remove_children()
        self._scroll_to_bottom()

    async def _add_notice(self, text: str, *, error: bool = False) -> None:
        log = self.query_one("#chat-log", VerticalScroll)
        classes = "notice error" if error else "notice"
        await log.mount(Static(sanitize_terminal_text(text), markup=False, classes=classes))
        self._scroll_to_bottom()

    def _set_status(self, text: str) -> None:
        self.query_one("#status-bar", Static).update(sanitize_terminal_text(text))

    def _update_title(self) -> None:
        conversation = self._service.conversation
        conversation_label = (
            f"conversation #{conversation.id}" if conversation is not None else "new conversation"
        )
        self.query_one("#title-bar", Static).update(
            sanitize_terminal_text(
                f" L.A.R.P.Y.  |  model: {self._service.model}  |  {conversation_label}"
            )
        )

    def _set_streaming(self, streaming: bool) -> None:
        self._streaming = streaming
        prompt = self.query_one("#prompt", Input)
        prompt.disabled = streaming
        if streaming:
            self._set_status(STREAMING_STATUS)
        else:
            self._stream_worker = None
            self._set_status(IDLE_STATUS)
            if not self._exiting:
                prompt.focus()

    def _scroll_to_bottom(self) -> None:
        log = self.query_one("#chat-log", VerticalScroll)
        log.scroll_end(animate=False)
        self.call_after_refresh(log.scroll_end, animate=False)
