import { renderMarkdown } from "./markdown.js";

const $ = (id) => document.getElementById(id);

const els = {
  titlebarContext: $("titlebar-context"),
  btnPin: $("btn-pin"),
  btnSettingsTop: $("btn-settings-top"),
  btnNewChat: $("btn-new-chat"),
  conversationList: $("conversation-list"),
  modelIndicator: $("model-indicator"),
  hotkeyIndicator: $("hotkey-indicator"),
  btnSettings: $("btn-settings"),
  chatScroll: $("chat-scroll"),
  emptyState: $("empty-state"),
  messageList: $("message-list"),
  streamBanner: $("stream-banner"),
  streamStatus: $("stream-status"),
  btnStop: $("btn-stop"),
  input: $("input"),
  btnCapture: $("btn-capture"),
  btnAttach: $("btn-attach"),
  btnThink: $("btn-think"),
  btnSend: $("btn-send"),
  composerModel: $("composer-model"),
  footerModel: $("footer-model"),
  footerProvider: $("footer-provider"),
  toast: $("toast"),
  renameModal: $("rename-modal"),
  renameForm: $("rename-form"),
  renameInput: $("rename-input"),
  renameError: $("rename-error"),
  deleteModal: $("delete-modal"),
  deleteText: $("delete-text"),
  deleteConfirm: $("delete-confirm"),
  modelModal: $("model-modal"),
  modelForm: $("model-form"),
  modelCurrent: $("model-current"),
  modelInput: $("model-input"),
  modelError: $("model-error"),
  settingsModal: $("settings-modal"),
  settingsTheme: $("settings-theme"),
  settingsOnTop: $("settings-on-top"),
  settingsHotkey: $("settings-hotkey"),
  settingsHotkeyStatus: $("settings-hotkey-status"),
  settingsProvider: $("settings-provider"),
  settingsModel: $("settings-model"),
  settingsBaseUrl: $("settings-base-url"),
  settingsTimeout: $("settings-timeout"),
  settingsCapabilities: $("settings-capabilities"),
  settingsDbPath: $("settings-db-path"),
  settingsVersion: $("settings-version"),
  settingsChangeModel: $("settings-change-model"),
  settingsSave: $("settings-save"),
};

const state = {
  ready: false,
  conversations: [],
  activeConversation: null,
  messages: [],
  notices: [],
  model: "",
  capabilities: {
    supports_streaming: true,
    supports_vision: false,
    supports_reasoning: false,
  },
  settings: {},
  app: {},
  ui: {
    theme: "midnight",
    always_on_top: false,
    hotkey: "Ctrl+Shift+Space",
    themes: ["midnight", "phosphor", "amber"],
    hotkey_active: false,
    hotkey_error: null,
  },
  streaming: false,
  activeTurnId: null,
  cancelRequested: false,
  streamStatusText: "Thinking…",
  liveAssistantKey: null,
  autoScroll: true,
  thinkEnabled: false,
  renderScheduled: false,
  lastLiveRender: 0,
  pendingRenameId: null,
  pendingDeleteId: null,
  toastTimer: null,
};

let localKeyCounter = 0;

function nextKey() {
  localKeyCounter += 1;
  return `local-${localKeyCounter}`;
}

function formatTime(iso, withDate = false) {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const now = new Date();
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (sameDay) return time;
  const opts =
    date.getFullYear() === now.getFullYear()
      ? { month: "short", day: "numeric" }
      : { year: "numeric", month: "short", day: "numeric" };
  const day = date.toLocaleDateString([], opts);
  return withDate ? `${day} ${time}` : day;
}

function normalizeStoredMessages(messages) {
  return (messages || []).map((message) => ({
    key: message.id != null ? `msg-${message.id}` : nextKey(),
    id: message.id ?? null,
    role: message.role,
    content: String(message.content ?? ""),
    created_at: message.created_at ?? null,
    streaming: false,
    thinking: false,
    status: "",
    statusClass: "",
  }));
}

function getApi() {
  if (window.pywebview && window.pywebview.api) return window.pywebview.api;
  return null;
}

async function apiCall(method, ...args) {
  const api = getApi();
  if (!api || typeof api[method] !== "function") {
    throw new Error("The desktop backend bridge is not available.");
  }
  try {
    return await api[method](...args);
  } catch (error) {
    const message =
      error && typeof error === "object" && error.message
        ? String(error.message)
        : String(error || "Unknown error");
    throw new Error(message);
  }
}

function showToast(message, isError = false) {
  els.toast.textContent = String(message);
  els.toast.classList.toggle("error", Boolean(isError));
  els.toast.classList.remove("hidden");
  if (state.toastTimer) clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => {
    els.toast.classList.add("hidden");
  }, 3600);
}

function activeModal() {
  return document.querySelector(".modal-backdrop:not(.hidden)");
}

function openModal(modal) {
  for (const other of document.querySelectorAll(".modal-backdrop")) {
    if (other !== modal) other.classList.add("hidden");
  }
  modal.classList.remove("hidden");
}

function closeModal(modal) {
  modal.classList.add("hidden");
  if (modal.id === "rename-modal") state.pendingRenameId = null;
  if (modal.id === "delete-modal") state.pendingDeleteId = null;
}

function closeAllModals() {
  for (const modal of document.querySelectorAll(".modal-backdrop")) {
    closeModal(modal);
  }
}

function applyTheme() {
  const theme = state.ui.theme || "midnight";
  document.documentElement.dataset.theme = theme;
}

function applyPreferencesPayload(payload) {
  if (!payload || typeof payload !== "object") return;
  state.ui = { ...state.ui, ...payload };
  applyTheme();
  els.btnPin.setAttribute("aria-pressed", state.ui.always_on_top ? "true" : "false");
  els.btnPin.classList.toggle("active", Boolean(state.ui.always_on_top));
  els.hotkeyIndicator.textContent = state.ui.hotkey ? `Hotkey: ${state.ui.hotkey}` : "";
  if (!els.settingsModal.classList.contains("hidden")) populateSettings();
}

function applyBootstrap(data) {
  state.settings = data.settings || {};
  state.app = data.app || {};
  state.capabilities = {
    ...state.capabilities,
    ...(data.capabilities || {}),
  };
  state.conversations = Array.isArray(data.conversations) ? data.conversations : [];
  state.activeConversation = data.active_conversation || null;
  state.messages = normalizeStoredMessages(data.messages || []);
  state.notices = [];
  state.model = data.model || state.settings.model || "";
  state.streaming = Boolean(data.streaming);
  state.activeTurnId = null;
  state.cancelRequested = false;
  state.liveAssistantKey = null;
  applyPreferencesPayload(data.ui || {});
  if (data.startup_error) {
    state.notices.push({
      key: nextKey(),
      text: `Could not load conversation history: ${data.startup_error}`,
      error: true,
    });
  }
  renderAll(true);
}

function applyStatePayload(data, { replaceMessages = false, clearNotices = false } = {}) {
  if (!data || typeof data !== "object") return;
  if (Array.isArray(data.conversations)) state.conversations = data.conversations;
  if ("active_conversation" in data) state.activeConversation = data.active_conversation || null;
  if ("model" in data && typeof data.model === "string") state.model = data.model;
  if (data.capabilities && typeof data.capabilities === "object") {
    state.capabilities = { ...state.capabilities, ...data.capabilities };
  }
  if ("streaming" in data) state.streaming = Boolean(data.streaming);
  if (replaceMessages && Array.isArray(data.messages)) {
    state.messages = normalizeStoredMessages(data.messages);
  }
  if (clearNotices) state.notices = [];
  if (!state.streaming) {
    state.activeTurnId = null;
    state.cancelRequested = false;
    state.liveAssistantKey = null;
  }
  renderAll(false);
}

function modelDisplayName(model) {
  const text = String(model || "");
  return text || "(no model)";
}

function capabilitiesLabel() {
  const caps = state.capabilities;
  const parts = [];
  parts.push(caps.supports_streaming ? "streaming" : "non-streaming");
  parts.push(caps.supports_vision ? "vision" : "text-only");
  parts.push(caps.supports_reasoning ? "reasoning" : "reasoning unsupported");
  return parts.join(" · ");
}

function renderHeader() {
  if (state.activeConversation) {
    els.titlebarContext.textContent = `#${state.activeConversation.id} · ${state.activeConversation.title}`;
  } else {
    els.titlebarContext.textContent = "new conversation";
  }
  const model = modelDisplayName(state.model);
  els.modelIndicator.textContent = `${model}`;
  els.modelIndicator.title = `Model: ${model}`;
  els.composerModel.textContent = model;
  els.composerModel.title = `Switch model (current: ${model})`;
  els.footerModel.textContent = `model: ${model}`;
  els.footerProvider.textContent = `provider: ${state.settings.provider || "unknown"}`;
  const thinkSupported = Boolean(state.capabilities.supports_reasoning);
  if (!thinkSupported) state.thinkEnabled = false;
  els.btnThink.disabled = !thinkSupported;
  els.btnThink.setAttribute("aria-pressed", state.thinkEnabled ? "true" : "false");
  els.btnThink.title = thinkSupported
    ? "Toggle reasoning mode for supported models"
    : "Reasoning is not supported by the active model/provider";
}

function renderSidebar() {
  els.conversationList.replaceChildren();
  if (!state.conversations.length) {
    const empty = document.createElement("div");
    empty.className = "conversation-empty";
    empty.textContent = "No conversations yet. Start a new chat.";
    els.conversationList.appendChild(empty);
    return;
  }
  const activeId = state.activeConversation ? state.activeConversation.id : null;
  for (const conversation of state.conversations) {
    const item = document.createElement("div");
    item.className = "conversation-item";
    item.dataset.id = String(conversation.id);
    item.setAttribute("role", "button");
    item.setAttribute("tabindex", "0");
    item.title = conversation.title;
    if (conversation.id === activeId) item.classList.add("active");

    const main = document.createElement("div");
    main.className = "conv-main";
    const title = document.createElement("span");
    title.className = "conv-title";
    title.textContent = conversation.title || "(untitled)";
    const meta = document.createElement("span");
    meta.className = "conv-meta";
    const count = Number(conversation.message_count || 0);
    const when = formatTime(conversation.updated_at);
    meta.textContent = `${count} msg${count === 1 ? "" : "s"}${when ? ` · ${when}` : ""}`;
    main.append(title, meta);

    const actions = document.createElement("div");
    actions.className = "conv-actions";
    const renameBtn = document.createElement("button");
    renameBtn.type = "button";
    renameBtn.className = "conv-action rename";
    renameBtn.dataset.action = "rename";
    renameBtn.title = "Rename conversation";
    renameBtn.setAttribute("aria-label", "Rename conversation");
    renameBtn.textContent = "✎";
    const deleteBtn = document.createElement("button");
    deleteBtn.type = "button";
    deleteBtn.className = "conv-action delete";
    deleteBtn.dataset.action = "delete";
    deleteBtn.title = "Delete conversation";
    deleteBtn.setAttribute("aria-label", "Delete conversation");
    deleteBtn.textContent = "×";
    actions.append(renameBtn, deleteBtn);

    item.append(main, actions);
    els.conversationList.appendChild(item);
  }
}

function buildMessageElement(message) {
  const article = document.createElement("article");
  article.className = `message ${message.role}`;
  article.dataset.key = message.key;

  const meta = document.createElement("div");
  meta.className = "message-meta";
  const role = document.createElement("span");
  role.className = "msg-role";
  role.textContent = message.role === "user" ? "You" : "L.A.R.P.Y.";
  meta.appendChild(role);

  const time = document.createElement("span");
  time.className = "msg-time";
  time.textContent = formatTime(message.created_at, true);
  if (time.textContent) meta.appendChild(time);

  const status = document.createElement("span");
  status.className = "msg-status";
  if (message.status) {
    status.textContent = message.status;
    if (message.statusClass) status.classList.add(message.statusClass);
    if (message.streaming) status.classList.add("streaming-status");
    meta.appendChild(status);
  }
  article.appendChild(meta);

  const body = document.createElement("div");
  body.className = "message-body";
  if (message.role === "assistant") {
    body.classList.add("markdown-body");
    const isStreaming = Boolean(message.streaming);
    const isThinking = Boolean(message.thinking) && !message.content;
    article.classList.toggle("streaming", isStreaming);
    article.classList.toggle("thinking", isThinking);
    if (message.content) {
      body.innerHTML = renderMarkdown(message.content);
    } else if (isThinking) {
      body.innerHTML =
        '<span class="thinking-line"><span class="thinking-dots">•••</span> Thinking…</span>';
    }
  } else {
    body.textContent = message.content;
  }
  article.appendChild(body);
  return article;
}

function renderMessages(forceScroll = false) {
  els.messageList.replaceChildren();
  const hasContent = state.messages.length > 0 || state.notices.length > 0;
  els.emptyState.classList.toggle("hidden", hasContent);

  for (const message of state.messages) {
    els.messageList.appendChild(buildMessageElement(message));
  }
  for (const notice of state.notices) {
    const div = document.createElement("div");
    div.className = `notice${notice.error ? " error" : ""}`;
    div.textContent = notice.text;
    els.messageList.appendChild(div);
  }
  if (forceScroll) {
    state.autoScroll = true;
  }
  scrollToBottom(state.autoScroll || forceScroll);
}

function renderComposerState() {
  els.btnSend.disabled = state.streaming;
  els.btnSend.textContent = state.streaming ? "…" : "Send ↵";
  els.streamBanner.classList.toggle("hidden", !state.streaming);
  if (state.streaming) {
    els.streamStatus.textContent = state.cancelRequested ? "Cancelling…" : state.streamStatusText;
    els.btnStop.disabled = state.cancelRequested;
  } else {
    els.btnStop.disabled = false;
  }
}

function renderAll(forceScroll = false) {
  renderSidebar();
  renderHeader();
  renderMessages(forceScroll);
  renderComposerState();
}

function scrollToBottom(force = false) {
  if (!force && !state.autoScroll) return;
  els.chatScroll.scrollTop = els.chatScroll.scrollHeight;
}

function autoResizeInput() {
  els.input.style.height = "auto";
  els.input.style.height = `${Math.min(els.input.scrollHeight, 140)}px`;
}

function addNotice(text, isError = false) {
  state.notices.push({ key: nextKey(), text: String(text), error: Boolean(isError) });
  renderMessages(false);
}

function populateSettings() {
  const settings = state.settings || {};
  const ui = state.ui || {};
  els.settingsTheme.value = ui.theme || "midnight";
  els.settingsOnTop.checked = Boolean(ui.always_on_top);
  els.settingsHotkey.textContent = ui.hotkey || "";
  if (ui.hotkey_active) {
    els.settingsHotkeyStatus.textContent = "Hotkey is active.";
  } else if (ui.hotkey_error) {
    els.settingsHotkeyStatus.textContent = ui.hotkey_error;
  } else {
    els.settingsHotkeyStatus.textContent = "Hotkey is not active.";
  }
  els.settingsProvider.textContent = settings.provider || "";
  els.settingsModel.textContent = modelDisplayName(state.model);
  els.settingsBaseUrl.textContent = settings.base_url || "";
  const timeout = settings.request_timeout;
  els.settingsTimeout.textContent = timeout ? `${timeout}s` : "";
  els.settingsCapabilities.textContent = capabilitiesLabel();
  els.settingsDbPath.textContent = settings.db_path || "";
  els.settingsVersion.textContent = state.app.version || "";
}

function openSettings() {
  populateSettings();
  openModal(els.settingsModal);
}

function openRenameModal(conversationId) {
  const conversation = state.conversations.find((item) => item.id === conversationId);
  if (!conversation) return;
  state.pendingRenameId = conversationId;
  els.renameInput.value = conversation.title || "";
  els.renameError.classList.add("hidden");
  els.renameError.textContent = "";
  openModal(els.renameModal);
  els.renameInput.focus();
  els.renameInput.select();
}

function openDeleteModal(conversationId) {
  const conversation = state.conversations.find((item) => item.id === conversationId);
  if (!conversation) return;
  state.pendingDeleteId = conversationId;
  els.deleteText.textContent = `Delete "${conversation.title}"? This permanently removes the conversation and its messages from local storage.`;
  openModal(els.deleteModal);
  els.deleteConfirm.focus();
}

function openModelModal() {
  els.modelCurrent.textContent = modelDisplayName(state.model);
  els.modelInput.value = state.model;
  els.modelError.classList.add("hidden");
  els.modelError.textContent = "";
  openModal(els.modelModal);
  els.modelInput.focus();
  els.modelInput.select();
}

async function newConversation() {
  if (!state.ready) return;
  if (state.streaming) {
    showToast("Stop the current reply before starting a new chat.", true);
    return;
  }
  try {
    const data = await apiCall("new_conversation");
    applyStatePayload(data, { replaceMessages: true, clearNotices: true });
    els.input.focus();
  } catch (error) {
    addNotice(`Error: ${error.message}`, true);
  }
}

async function switchConversation(conversationId) {
  if (!state.ready) return;
  if (state.streaming) {
    showToast("Stop the current reply before switching conversations.", true);
    return;
  }
  if (state.activeConversation && state.activeConversation.id === conversationId) return;
  try {
    const data = await apiCall("load_conversation", conversationId);
    applyStatePayload(data, { replaceMessages: true, clearNotices: true });
    els.input.focus();
  } catch (error) {
    addNotice(`Error: ${error.message}`, true);
  }
}

async function sendCurrentMessage() {
  if (!state.ready || state.streaming) return;
  const rawText = els.input.value;
  const trimmed = rawText.trim();
  if (!trimmed) return;

  els.input.value = "";
  autoResizeInput();

  const userMessage = {
    key: nextKey(),
    id: null,
    role: "user",
    content: trimmed,
    created_at: new Date().toISOString(),
    streaming: false,
    thinking: false,
    status: "",
    statusClass: "",
  };
  const assistantMessage = {
    key: nextKey(),
    id: null,
    role: "assistant",
    content: "",
    created_at: null,
    streaming: true,
    thinking: true,
    status: "Thinking…",
    statusClass: "",
  };
  state.messages.push(userMessage, assistantMessage);
  state.streaming = true;
  state.cancelRequested = false;
  state.activeTurnId = null;
  state.streamStatusText = "Thinking…";
  state.liveAssistantKey = assistantMessage.key;
  renderMessages(true);
  renderComposerState();

  try {
    const result = await apiCall("send_message", rawText);
    if (state.streaming && result && result.turn_id) {
      state.activeTurnId = result.turn_id;
    }
  } catch (error) {
    state.streaming = false;
    state.cancelRequested = false;
    state.liveAssistantKey = null;
    state.messages = state.messages.filter(
      (message) => message.key !== userMessage.key && message.key !== assistantMessage.key,
    );
    if (!els.input.value.trim()) {
      els.input.value = rawText;
      autoResizeInput();
    }
    state.notices.push({ key: nextKey(), text: `Error: ${error.message}`, error: true });
    renderAll(true);
    els.input.focus();
  }
}

async function cancelGeneration() {
  if (!state.streaming || state.cancelRequested) return;
  state.cancelRequested = true;
  renderComposerState();
  try {
    const result = await apiCall("cancel_generation");
    if (!result || !result.cancelled) {
      state.cancelRequested = false;
      renderComposerState();
    }
  } catch (error) {
    state.cancelRequested = false;
    renderComposerState();
    showToast(`Could not cancel generation: ${error.message}`, true);
  }
}

function findLiveAssistant() {
  if (!state.liveAssistantKey) return null;
  return state.messages.find((message) => message.key === state.liveAssistantKey) || null;
}

function flushLiveRender() {
  state.renderScheduled = false;
  const message = findLiveAssistant();
  if (!message) return;
  const element = els.messageList.querySelector(
    `[data-key="${typeof CSS !== "undefined" && CSS.escape ? CSS.escape(message.key) : message.key}"]`,
  );
  if (!element) {
    renderMessages(false);
    return;
  }
  element.classList.remove("thinking");
  element.classList.add("streaming");
  const body = element.querySelector(".message-body");
  if (body) body.innerHTML = renderMarkdown(message.content);
  const status = element.querySelector(".msg-status");
  if (status) {
    status.textContent = message.status;
    status.classList.add("streaming-status");
  }
  state.lastLiveRender = performance.now();
  scrollToBottom(false);
}

function scheduleLiveRender() {
  if (state.renderScheduled) return;
  state.renderScheduled = true;
  const elapsed = performance.now() - state.lastLiveRender;
  const delay = Math.max(0, 45 - elapsed);
  setTimeout(flushLiveRender, delay);
}

function handleTextDelta(event) {
  const text = typeof event.text === "string" ? event.text : "";
  if (!text) return;
  if (!state.streaming) {
    state.streaming = true;
    state.cancelRequested = false;
  }
  if (event.turn_id && !state.activeTurnId) state.activeTurnId = event.turn_id;
  let message = findLiveAssistant();
  if (!message) {
    message = {
      key: nextKey(),
      id: null,
      role: "assistant",
      content: "",
      created_at: null,
      streaming: true,
      thinking: true,
      status: "Thinking…",
      statusClass: "",
    };
    state.liveAssistantKey = message.key;
    state.messages.push(message);
    renderMessages(false);
    renderComposerState();
  }
  message.thinking = false;
  message.status = "Generating…";
  state.streamStatusText = "Generating…";
  message.content += text;
  renderComposerState();
  scheduleLiveRender();
}

function handleTurnComplete(event) {
  state.streaming = false;
  state.cancelRequested = false;
  state.activeTurnId = null;
  state.liveAssistantKey = null;
  state.streamStatusText = "Thinking…";
  state.messages = normalizeStoredMessages(event.messages || []);
  state.conversations = Array.isArray(event.conversations) ? event.conversations : state.conversations;
  state.activeConversation = event.active_conversation || null;
  if (typeof event.model === "string") state.model = event.model;
  if (event.capabilities) state.capabilities = { ...state.capabilities, ...event.capabilities };
  renderAll(true);
  els.input.focus();
}

function handleTurnStopped(event, kind) {
  const partial = Boolean(event.partial);
  state.streaming = false;
  state.cancelRequested = false;
  state.activeTurnId = null;
  state.liveAssistantKey = null;
  state.streamStatusText = "Thinking…";

  const index = state.messages.findIndex(
    (message) => message.role === "assistant" && message.streaming,
  );
  if (index !== -1) {
    const message = state.messages[index];
    message.streaming = false;
    message.thinking = false;
    if (!message.content.trim()) {
      state.messages.splice(index, 1);
    } else {
      message.status = "partial · not saved";
      message.statusClass = "error-status";
    }
  }

  if (kind === "cancelled") {
    state.notices.push({
      key: nextKey(),
      text: partial
        ? "Generation cancelled. The partial reply was not saved."
        : "Generation cancelled.",
      error: Boolean(partial),
    });
  } else {
    const messageText = event.message || "Unknown provider error";
    state.notices.push({
      key: nextKey(),
      text: `Error: ${messageText}${partial ? " The reply was not saved." : ""}`,
      error: true,
    });
  }

  if (Array.isArray(event.conversations)) state.conversations = event.conversations;
  if ("active_conversation" in event) state.activeConversation = event.active_conversation || null;
  if (typeof event.model === "string") state.model = event.model;
  if (event.capabilities) state.capabilities = { ...state.capabilities, ...event.capabilities };
  renderAll(true);
  els.input.focus();
}

function handleBackendEvent(rawEvent) {
  let event = rawEvent;
  if (typeof event === "string") {
    try {
      event = JSON.parse(event);
    } catch {
      return;
    }
  }
  if (!event || typeof event !== "object") return;
  switch (event.type) {
    case "turn_started":
      if (state.streaming && event.turn_id) state.activeTurnId = event.turn_id;
      break;
    case "text_delta":
      handleTextDelta(event);
      break;
    case "turn_complete":
      handleTurnComplete(event);
      break;
    case "turn_cancelled":
      handleTurnStopped(event, "cancelled");
      break;
    case "turn_error":
      handleTurnStopped(event, "error");
      break;
    default:
      break;
  }
}

window.LarpyDesktop = { onEvent: handleBackendEvent };

async function submitRename(event) {
  event.preventDefault();
  const conversationId = state.pendingRenameId;
  if (conversationId == null) return;
  const title = els.renameInput.value.trim();
  if (!title) {
    els.renameError.textContent = "Title must not be empty.";
    els.renameError.classList.remove("hidden");
    return;
  }
  try {
    const data = await apiCall("rename_conversation", conversationId, title);
    applyStatePayload(data, { replaceMessages: false });
    closeModal(els.renameModal);
    showToast("Conversation renamed.");
  } catch (error) {
    els.renameError.textContent = error.message;
    els.renameError.classList.remove("hidden");
  }
}

async function confirmDelete() {
  const conversationId = state.pendingDeleteId;
  if (conversationId == null) return;
  els.deleteConfirm.disabled = true;
  try {
    const data = await apiCall("delete_conversation", conversationId);
    applyStatePayload(data, { replaceMessages: true, clearNotices: true });
    closeModal(els.deleteModal);
    showToast("Conversation deleted.");
    els.input.focus();
  } catch (error) {
    showToast(`Could not delete conversation: ${error.message}`, true);
  } finally {
    els.deleteConfirm.disabled = false;
  }
}

async function submitModel(event) {
  event.preventDefault();
  const model = els.modelInput.value.trim();
  if (!model) {
    els.modelError.textContent = "Model id must not be empty.";
    els.modelError.classList.remove("hidden");
    return;
  }
  try {
    const data = await apiCall("set_model", model);
    if (data && typeof data.model === "string") state.model = data.model;
    if (data && data.capabilities) {
      state.capabilities = { ...state.capabilities, ...data.capabilities };
    }
    renderHeader();
    renderComposerState();
    closeModal(els.modelModal);
    showToast(`Model switched to ${state.model} for this session.`);
  } catch (error) {
    els.modelError.textContent = error.message;
    els.modelError.classList.remove("hidden");
  }
}

async function savePreferences() {
  try {
    const payload = await apiCall("save_preferences", {
      theme: els.settingsTheme.value,
      always_on_top: els.settingsOnTop.checked,
    });
    applyPreferencesPayload(payload);
    showToast("Preferences saved.");
  } catch (error) {
    showToast(`Could not save preferences: ${error.message}`, true);
  }
}

async function toggleAlwaysOnTop() {
  try {
    const payload = await apiCall("window_toggle_on_top");
    applyPreferencesPayload(payload);
    showToast(state.ui.always_on_top ? "Window pinned on top." : "Window unpinned.");
  } catch (error) {
    showToast(`Could not update window: ${error.message}`, true);
  }
}

function bindEvents() {
  els.btnNewChat.addEventListener("click", () => {
    newConversation();
  });
  els.btnSettings.addEventListener("click", openSettings);
  els.btnSettingsTop.addEventListener("click", openSettings);
  els.btnPin.addEventListener("click", () => {
    toggleAlwaysOnTop();
  });
  els.settingsSave.addEventListener("click", () => {
    savePreferences();
  });
  els.settingsChangeModel.addEventListener("click", () => {
    closeModal(els.settingsModal);
    openModelModal();
  });
  els.btnCapture.addEventListener("click", () => {
    showToast("Screen capture is coming in a future milestone (local OCR, no image upload).");
  });
  els.btnThink.addEventListener("click", () => {
    if (!state.capabilities.supports_reasoning) return;
    state.thinkEnabled = !state.thinkEnabled;
    els.btnThink.setAttribute("aria-pressed", state.thinkEnabled ? "true" : "false");
  });
  els.composerModel.addEventListener("click", openModelModal);
  els.btnSend.addEventListener("click", () => {
    sendCurrentMessage();
  });
  els.btnStop.addEventListener("click", () => {
    cancelGeneration();
  });

  els.input.addEventListener("input", () => {
    autoResizeInput();
  });
  els.input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      sendCurrentMessage();
    }
  });

  els.chatScroll.addEventListener("scroll", () => {
    const distance = els.chatScroll.scrollHeight - els.chatScroll.scrollTop - els.chatScroll.clientHeight;
    state.autoScroll = distance < 90;
  });

  els.conversationList.addEventListener("click", (event) => {
    const actionButton = event.target.closest("button[data-action]");
    if (actionButton) {
      event.stopPropagation();
      const item = actionButton.closest(".conversation-item");
      if (!item) return;
      const id = Number(item.dataset.id);
      if (actionButton.dataset.action === "rename") openRenameModal(id);
      if (actionButton.dataset.action === "delete") openDeleteModal(id);
      return;
    }
    const item = event.target.closest(".conversation-item");
    if (item) {
      switchConversation(Number(item.dataset.id));
    }
  });
  els.conversationList.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    if (event.target.closest("button")) return;
    const item = event.target.closest(".conversation-item");
    if (!item) return;
    event.preventDefault();
    switchConversation(Number(item.dataset.id));
  });

  els.messageList.addEventListener("click", (event) => {
    const link = event.target.closest("a[data-external-link]");
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href") || "";
    apiCall("open_external", href).catch((error) => {
      showToast(error.message || "Could not open link.", true);
    });
  });

  els.renameForm.addEventListener("submit", submitRename);
  els.deleteConfirm.addEventListener("click", () => {
    confirmDelete();
  });
  els.modelForm.addEventListener("submit", submitModel);

  for (const button of document.querySelectorAll("[data-close-modal]")) {
    button.addEventListener("click", () => {
      const modal = $(button.dataset.closeModal);
      if (modal) closeModal(modal);
    });
  }
  for (const modal of document.querySelectorAll(".modal-backdrop")) {
    modal.addEventListener("mousedown", (event) => {
      if (event.target === modal) closeModal(modal);
    });
  }

  document.addEventListener("keydown", (event) => {
    const modal = activeModal();
    if (event.key === "Escape") {
      if (modal) {
        event.preventDefault();
        closeModal(modal);
        return;
      }
      if (state.streaming) {
        event.preventDefault();
        cancelGeneration();
        return;
      }
      if (document.activeElement === els.input) {
        els.input.blur();
      }
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "n") {
      event.preventDefault();
      newConversation();
    } else if ((event.ctrlKey || event.metaKey) && event.key === ",") {
      event.preventDefault();
      openSettings();
    }
  });
}

function waitForApi(timeoutMs = 12000) {
  return new Promise((resolve, reject) => {
    const apiReady = () =>
      Boolean(
        window.pywebview &&
          window.pywebview.api &&
          typeof window.pywebview.api.bootstrap === "function",
      );
    if (apiReady()) {
      resolve();
      return;
    }
    let settled = false;
    const cleanup = () => {
      clearInterval(interval);
      clearTimeout(timeout);
      window.removeEventListener("pywebviewready", check);
    };
    const finish = (ok) => {
      if (settled) return;
      settled = true;
      cleanup();
      if (ok) resolve();
      else reject(new Error("Timed out waiting for the desktop bridge."));
    };
    const check = () => {
      if (apiReady()) finish(true);
    };
    const interval = setInterval(check, 50);
    const timeout = setTimeout(() => finish(false), timeoutMs);
    window.addEventListener("pywebviewready", check);
  });
}

async function init() {
  bindEvents();
  autoResizeInput();
  try {
    await waitForApi();
    const data = await apiCall("bootstrap");
    state.ready = true;
    applyBootstrap(data);
    els.input.focus();
  } catch (error) {
    state.ready = false;
    state.notices.push({
      key: nextKey(),
      text:
        "Could not connect to the L.A.R.P.Y. backend. Launch the app with `larpy` " +
        `from the project environment. (${error.message || error})`,
      error: true,
    });
    renderAll(false);
  }
}

init();
