import { renderMarkdown } from "./markdown.js";
import { icon } from "./icons.js";
import { MASCOT_META, mountMascot, setMascotState } from "./mascot.js";

const $ = (id) => document.getElementById(id);

const els = {
  titlebarContext: $("titlebar-context"),
  btnPin: $("btn-pin"),
  btnSettingsTop: $("btn-settings-top"),
  btnNewChat: $("btn-new-chat"),
  conversationList: $("conversation-list"),
  conversationSearch: $("conversation-search"),
  conversationCount: $("conversation-count"),
  connectionStatus: $("connection-status"),
  connectionDot: $("connection-dot"),
  connectionText: $("connection-text"),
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
  btnReader: $("btn-reader"),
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
  modelOptions: $("model-options"),
  modelRefresh: $("model-refresh"),
  modelDiscoveryStatus: $("model-discovery-status"),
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
  settingsCredentials: $("settings-credentials"),
  settingsConnectionResult: $("settings-connection-result"),
  settingsTestConnection: $("settings-test-connection"),
  settingsRefreshModels: $("settings-refresh-models"),
  settingsModelStatus: $("settings-model-status"),
  settingsSave: $("settings-save"),
  readerModal: $("reader-modal"),
  readerHistory: $("reader-history"),
  readerCapabilities: $("reader-capabilities"),
  readerCaptureRegion: $("reader-capture-region"),
  readerCaptureFull: $("reader-capture-full"),
  readerImportFile: $("reader-import-file"),
  readerDrop: $("reader-drop"),
  readerEmpty: $("reader-empty"),
  readerPreviewWrap: $("reader-preview-wrap"),
  readerImage: $("reader-image"),
  readerStatus: $("reader-status"),
  readerEditorWrap: $("reader-editor-wrap"),
  readerMeta: $("reader-meta"),
  readerWarnings: $("reader-warnings"),
  readerMarkdown: $("reader-markdown"),
  readerPreview: $("reader-preview"),
  readerZoomOut: $("reader-zoom-out"),
  readerZoomIn: $("reader-zoom-in"),
  readerZoomReset: $("reader-zoom-reset"),
  readerZoomLevel: $("reader-zoom-level"),
  readerSendRow: $("reader-send-row"),
  readerMode: $("reader-mode"),
  readerModeHint: $("reader-mode-hint"),
  readerQuestionWrap: $("reader-question-wrap"),
  readerQuestion: $("reader-question"),
  readerOcr: $("reader-ocr"),
  readerSave: $("reader-save"),
  readerSend: $("reader-send"),
};

const READER_MODE_HINTS = {
  explain: "Structured explanation of concepts and definitions.",
  math_tutor: "Step-by-step equations, rules, and intermediate steps.",
  solve: "Identify the problem and solve it with clear reasoning.",
  notes: "Organized study notes, formulas, and a concise summary.",
  quiz: "Practice questions with answers grounded in the page.",
  ask: "Ask a specific question about the extracted page.",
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
  searchQuery: "",
  searchTimer: null,
  searchRequestId: 0,
  connection: { status: "idle", message: "Connection not verified", detail: "" },
  discoveredModels: [],
  platform: {},
  view: "home",
  reader: {
    open: false,
    busy: false,
    extraction: null,
    extractions: [],
    zoom: 100,
    capabilities: {
      capture: null,
      ocr: { available: false, engine: null, version: null, reason: "" },
    },
  },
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
    source: message.source ?? null,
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

async function copyText(text) {
  const value = String(text ?? "");
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(value);
      return;
    }
  } catch {
    /* fall back to execCommand below */
  }
  const helper = document.createElement("textarea");
  helper.value = value;
  helper.setAttribute("readonly", "");
  helper.style.position = "fixed";
  helper.style.opacity = "0";
  document.body.appendChild(helper);
  helper.select();
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } finally {
    helper.remove();
  }
  if (!copied) throw new Error("Clipboard is unavailable.");
}

async function handleCopyAction(event) {
  const codeBtn = event.target.closest('[data-action="copy-code"]');
  if (codeBtn) {
    event.preventDefault();
    const wrap = codeBtn.closest(".code-block-wrap");
    const code = wrap ? wrap.querySelector("pre code") : null;
    if (!code) return true;
    try {
      await copyText(code.textContent || "");
      codeBtn.textContent = "Copied";
      codeBtn.classList.add("copied");
      setTimeout(() => {
        if (codeBtn.isConnected) {
          codeBtn.textContent = "Copy";
          codeBtn.classList.remove("copied");
        }
      }, 1400);
    } catch (error) {
      showToast(`Could not copy code: ${error.message}`, true);
    }
    return true;
  }
  const msgBtn = event.target.closest('[data-action="copy-message"]');
  if (msgBtn) {
    event.preventDefault();
    const article = msgBtn.closest(".message");
    const key = article ? article.dataset.key : null;
    const message = state.messages.find((item) => item.key === key);
    if (!message) return true;
    try {
      await copyText(message.content);
      const label = msgBtn.querySelector("span");
      msgBtn.classList.add("copied");
      if (label) label.textContent = "Copied";
      setTimeout(() => {
        if (msgBtn.isConnected) {
          msgBtn.classList.remove("copied");
          if (label) label.textContent = "Copy";
        }
      }, 1400);
    } catch (error) {
      showToast(`Could not copy message: ${error.message}`, true);
    }
    return true;
  }
  return false;
}

function setConnectionState(status, message, detail = "") {
  state.connection = { status, message: String(message || ""), detail: String(detail || "") };
  renderConnectionStatus();
}

function renderConnectionStatus() {
  if (!els.connectionStatus || !els.connectionDot || !els.connectionText) return;
  const connection = state.connection || { status: "idle", message: "Connection not verified", detail: "" };
  els.connectionStatus.className = `connection-pill ${connection.status}`;
  els.connectionDot.className = `status-dot ${connection.status}`;
  els.connectionText.textContent = connection.message;
  const title =
    connection.status === "ok"
      ? `Connected. ${connection.detail}`
      : connection.status === "error"
        ? `Connection issue: ${connection.detail || connection.message}`
        : connection.status === "testing"
          ? "Running a real minimal provider completion..."
          : "Connection not verified yet. Open Settings to run a real connection test.";
  els.connectionStatus.title = title;
  if (NEW_UI) {
    const homeChip = $("home-connection-chip");
    if (homeChip) homeChip.className = `status-chip ${connection.status}`;
    const homeText = $("home-connection-text");
    if (homeText) homeText.textContent = connection.message;
    const homeDot = $("home-connection-dot");
    if (homeDot) homeDot.className = `status-dot ${connection.status}`;
    const homeChipText = $("home-connection-chip-text");
    if (homeChipText) homeChipText.textContent = connection.message;
    updateAssistantVisuals();
  }
  renderSettingsConnection();
}

function renderSettingsConnection() {
  if (!els.settingsConnectionResult) return;
  const connection = state.connection || { status: "idle", message: "", detail: "" };
  const box = els.settingsConnectionResult;
  if (connection.status === "idle") {
    box.className = "connection-result";
    box.textContent =
      "Not verified yet. A successful test sends a tiny real completion request to the active model.";
    return;
  }
  if (connection.status === "testing") {
    box.className = "connection-result testing";
    box.textContent = connection.detail || "Contacting backend and provider…";
    return;
  }
  if (connection.status === "ok") {
    box.className = "connection-result ok";
    box.textContent = `Connected. ${connection.detail}`;
    return;
  }
  box.className = "connection-result error";
  box.textContent = `Connection failed: ${connection.detail || connection.message}`;
}

function populateModelOptions() {
  if (!els.modelOptions) return;
  els.modelOptions.replaceChildren();
  for (const model of state.discoveredModels) {
    const option = document.createElement("option");
    option.value = model;
    els.modelOptions.appendChild(option);
  }
}

async function discoverModels(statusEl) {
  const status = statusEl || els.settingsModelStatus;
  if (status) status.textContent = "Discovering models from the provider…";
  els.settingsRefreshModels.disabled = true;
  els.modelRefresh.disabled = true;
  try {
    const data = await apiCall("list_models");
    const models = Array.isArray(data && data.models) ? data.models : [];
    state.discoveredModels = models;
    populateModelOptions();
    if (status) {
      const currentKnown = models.includes(state.model);
      status.textContent = `${models.length} model${models.length === 1 ? "" : "s"} available${
        currentKnown ? "" : ` (active model ${state.model} not listed)`
      }.`;
    }
    showToast(`${models.length} models discovered.`);
  } catch (error) {
    if (status) status.textContent = `Model discovery failed: ${error.message}`;
  } finally {
    els.settingsRefreshModels.disabled = false;
    els.modelRefresh.disabled = false;
  }
}

async function testProviderConnection() {
  if (els.settingsTestConnection.disabled) return;
  els.settingsTestConnection.disabled = true;
  const originalLabel = els.settingsTestConnection.textContent;
  els.settingsTestConnection.textContent = "Testing…";
  setConnectionState(
    "testing",
    "Testing connection…",
    "Sending a real minimal completion request to the active model…",
  );
  try {
    const result = await apiCall("test_connection");
    const detail = `${result.model} replied "${result.reply}" in ${result.latency_ms} ms.`;
    setConnectionState("ok", "Connected", detail);
    showToast("Connection verified with a real completion.");
  } catch (error) {
    setConnectionState("error", "Connection failed", error.message);
    showToast("Connection test failed.", true);
  } finally {
    els.settingsTestConnection.disabled = false;
    els.settingsTestConnection.textContent = originalLabel;
  }
}

async function runConversationSearch(query, requestId) {
  try {
    const data = await apiCall("search_conversations", query);
    if (requestId !== state.searchRequestId) return;
    if (Array.isArray(data && data.conversations)) {
      state.conversations = data.conversations;
      renderSidebar();
    }
  } catch (error) {
    if (requestId === state.searchRequestId) {
      showToast(`Search failed: ${error.message}`, true);
    }
  }
}

function resetConversationSearch() {
  state.searchQuery = "";
  if (els.conversationSearch) els.conversationSearch.value = "";
  if (state.searchTimer) {
    clearTimeout(state.searchTimer);
    state.searchTimer = null;
  }
  state.searchRequestId += 1;
}

function scheduleConversationSearch() {
  state.searchQuery = els.conversationSearch.value.trim();
  if (state.searchTimer) clearTimeout(state.searchTimer);
  const query = state.searchQuery;
  const requestId = ++state.searchRequestId;
  state.searchTimer = setTimeout(() => {
    state.searchTimer = null;
    runConversationSearch(query, requestId);
  }, 180);
}

function refreshConversationSearch() {
  if (!state.searchQuery) return;
  if (state.searchTimer) {
    clearTimeout(state.searchTimer);
    state.searchTimer = null;
  }
  const query = state.searchQuery;
  const requestId = ++state.searchRequestId;
  runConversationSearch(query, requestId);
}

function clearTransientTurnState() {
  state.notices = [];
  state.messages = state.messages.filter(
    (message) => !(message.role === "assistant" && message.status === "partial · not saved"),
  );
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
  if (modal.id === "reader-modal") state.reader.open = false;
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
  state.platform = data.platform || {};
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
  resetConversationSearch();
  state.connection = { status: "idle", message: "Connection not verified", detail: "" };
  populateModelOptions();
  applyPreferencesPayload(data.ui || {});
  applyReaderState(data.reader || {});
  if (data.startup_error) {
    state.notices.push({
      key: nextKey(),
      text: `Could not load conversation history: ${data.startup_error}`,
      error: true,
    });
  }
  state.view = "home";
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
  refreshConversationSearch();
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
  let contextText = "new conversation";
  if (state.activeConversation) {
    contextText = `#${state.activeConversation.id} · ${state.activeConversation.title}`;
  }
  if (NEW_UI) {
    const viewLabel =
      state.view === "home"
        ? "Home"
        : state.view === "reader"
          ? "Reader"
          : state.view === "library"
            ? "Library"
            : state.view === "settings"
              ? "Settings"
              : "";
    els.titlebarContext.textContent =
      state.view === "home" ? "Home" : state.view === "chat" ? contextText : viewLabel;
    const chatTitle = $("chat-title");
    if (chatTitle) chatTitle.textContent = state.activeConversation ? state.activeConversation.title : "New conversation";
    const chatMeta = $("chat-meta");
    if (chatMeta) {
      chatMeta.textContent = state.activeConversation
        ? `#${state.activeConversation.id} · ${state.model || ""}`
        : state.model || "";
    }
    const renameBtn = $("btn-chat-rename");
    const deleteBtn = $("btn-chat-delete");
    if (renameBtn) renameBtn.disabled = !state.activeConversation;
    if (deleteBtn) deleteBtn.disabled = !state.activeConversation;
  } else {
    els.titlebarContext.textContent = contextText;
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
  if (els.conversationCount) {
    els.conversationCount.textContent = state.conversations.length
      ? String(state.conversations.length)
      : "";
  }
  if (!state.conversations.length) {
    const empty = document.createElement("div");
    empty.className = "conversation-empty";
    empty.textContent = state.searchQuery
      ? `No conversations match "${state.searchQuery}".`
      : "No conversations yet. Start a new chat or open the Reader.";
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
    renameBtn.innerHTML = icon("edit", 13);
    const deleteBtn = document.createElement("button");
    deleteBtn.type = "button";
    deleteBtn.className = "conv-action delete";
    deleteBtn.dataset.action = "delete";
    deleteBtn.title = "Delete conversation";
    deleteBtn.setAttribute("aria-label", "Delete conversation");
    deleteBtn.innerHTML = icon("trash", 13);
    actions.append(renameBtn, deleteBtn);

    item.append(main, actions);
    els.conversationList.appendChild(item);
  }
}

function sourceModeLabel(source) {
  if (!source) return "page";
  const kind = String(source.kind || "extraction");
  return kind.includes(":") ? kind.split(":")[1].replaceAll("_", " ") : "page";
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

  if (message.source && message.source.label) {
    const badge = document.createElement("span");
    badge.className = "msg-source-badge";
    badge.textContent = `Reader · ${sourceModeLabel(message.source)}`;
    badge.title = message.source.label;
    meta.appendChild(badge);
  }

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

  const actions = document.createElement("div");
  actions.className = "message-actions";
  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.className = "copy-btn";
  copyBtn.dataset.action = "copy-message";
  copyBtn.title = "Copy message";
  copyBtn.setAttribute("aria-label", "Copy message");
  copyBtn.innerHTML = `${icon("copy", 12)}<span>Copy</span>`;
  actions.appendChild(copyBtn);
  meta.appendChild(actions);
  article.appendChild(meta);

  const body = document.createElement("div");
  body.className = "message-body";
  const isReaderSource =
    message.role === "user" && message.source && String(message.source.kind || "").startsWith("extraction");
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
  } else if (isReaderSource) {
    const details = document.createElement("details");
    details.className = "reader-context-card";
    const summary = document.createElement("summary");
    const label = message.source && message.source.label ? message.source.label : "Extracted page";
    summary.textContent = `Page context · ${sourceModeLabel(message.source)} · ${label}`;
    const content = document.createElement("div");
    content.className = "markdown-body reader-context-body";
    content.innerHTML = renderMarkdown(message.content);
    details.append(summary, content);
    body.appendChild(details);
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
  if (NEW_UI) updateAssistantVisuals();
}

function renderAll(forceScroll = false) {
  renderSidebar();
  renderHeader();
  renderConnectionStatus();
  renderMessages(forceScroll);
  renderComposerState();
  if (NEW_UI) {
    renderHome();
    updateNavCounts();
    if (state.view === "library") renderLibrary();
    if (state.view === "home") renderHome();
    updateAssistantVisuals();
  }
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
  els.settingsCredentials.textContent = settings.credentials_configured
    ? "Configured via environment (.env) · hidden"
    : "Not configured";
  els.settingsDbPath.textContent = settings.db_path || "";
  els.settingsVersion.textContent = state.app.version || "";
  renderSettingsConnection();
}

function openSettings() {
  populateSettings();
  if (els.settingsModelStatus) els.settingsModelStatus.textContent = "";
  if (NEW_UI) {
    setView("settings");
    return;
  }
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
  els.modelDiscoveryStatus.textContent = state.discoveredModels.length
    ? `${state.discoveredModels.length} discovered models available.`
    : "";
  openModal(els.modelModal);
  els.modelInput.focus();
  els.modelInput.select();
  if (!state.discoveredModels.length) discoverModels(els.modelDiscoveryStatus);
}

async function newConversation() {
  if (!state.ready) return;
  if (state.streaming) {
    showToast("Stop the current reply before starting a new chat.", true);
    return;
  }
  try {
    const data = await apiCall("new_conversation");
    resetConversationSearch();
    applyStatePayload(data, { replaceMessages: true, clearNotices: true });
    if (NEW_UI) setView("chat");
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
    if (NEW_UI) setView("chat");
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
  clearTransientTurnState();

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
  setConnectionState("ok", "Connected", `Last reply completed with ${state.model}.`);
  renderAll(true);
  refreshConversationSearch();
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
  if (kind === "error") {
    setConnectionState("error", "Connection issue", event.message || "Provider request failed.");
  }
  renderAll(true);
  refreshConversationSearch();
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
    case "reader_ocr_started":
      if (state.reader.open) {
        setReaderStatus("Local OCR started (CPU)…");
      }
      break;
    case "reader_ocr_error":
      if (state.reader.open) {
        setReaderStatus(`OCR failed: ${event.message || "unknown error"}`, true);
      }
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
    setConnectionState(
      "idle",
      "Connection not verified",
      "Run Test connection to verify the newly selected model.",
    );
    renderHome();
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

function extractionFromResult(data) {
  if (!data || typeof data !== "object") return null;
  if (data.extraction && typeof data.extraction === "object") return data.extraction;
  if ("id" in data && "capture_id" in data) return data;
  return null;
}

function applyReaderState(reader) {
  if (!reader || typeof reader !== "object") return;
  if ("capture" in reader) state.reader.capabilities.capture = reader.capture || null;
  if (reader.ocr && typeof reader.ocr === "object") {
    state.reader.capabilities.ocr = { ...state.reader.capabilities.ocr, ...reader.ocr };
  }
  if (Array.isArray(reader.extractions)) state.reader.extractions = reader.extractions;
  renderReaderCapabilities();
  renderReaderHistory();
  if (NEW_UI) {
    updateNavCounts();
    renderHome();
    if (state.view === "library") renderLibrary();
  }
}

function renderReaderCapabilities() {
  if (!els.readerCapabilities) return;
  const capture = state.reader.capabilities.capture;
  const ocr = state.reader.capabilities.ocr || {};
  els.readerCapabilities.replaceChildren();
  const addChip = (text, ok = true, title = "") => {
    const chip = document.createElement("div");
    chip.className = `capability-chip${ok ? "" : " warn"}`;
    chip.textContent = text;
    if (title) chip.title = title;
    els.readerCapabilities.appendChild(chip);
  };
  if (!capture) {
    addChip("Reader backend unavailable", false);
  } else {
    addChip(capture.region ? "Region capture ready" : "Region capture unavailable", Boolean(capture.region));
    addChip(capture.fullscreen ? "Full-screen capture ready" : "Full-screen capture unavailable", Boolean(capture.fullscreen));
    addChip("Import · drag/drop · clipboard paste", Boolean(capture.image_import));
  }
  if (ocr.available) {
    const suffix = ocr.version ? ` ${ocr.version}` : "";
    addChip(`Local OCR: ${ocr.engine || "OCR"}${suffix} · CPU`, true);
  } else {
    addChip(
      `Local OCR unavailable${ocr.reason ? ` — ${ocr.reason}` : ""}`,
      false,
      ocr.reason || "Install the optional OCR extra.",
    );
  }
  if (NEW_UI) {
    const homeOcr = $("home-ocr-status");
    if (homeOcr) {
      homeOcr.textContent = ocr.available
        ? `${ocr.engine || "OCR"}${ocr.version ? ` ${ocr.version}` : ""} · CPU`
        : "Not installed (optional extra)";
      homeOcr.title = ocr.reason || "";
    }
  }
}

function renderReaderHistory() {
  if (!els.readerHistory) return;
  els.readerHistory.replaceChildren();
  const currentId = state.reader.extraction ? state.reader.extraction.id : null;
  if (!state.reader.extractions.length) {
    const empty = document.createElement("div");
    empty.className = "reader-hint";
    empty.textContent = "No saved pages yet.";
    els.readerHistory.appendChild(empty);
    return;
  }
  for (const item of state.reader.extractions) {
    const row = document.createElement("div");
    row.className = "reader-history-item" + (item.id === currentId ? " active" : "");
    const open = document.createElement("button");
    open.type = "button";
    open.className = "reader-history-open";
    open.title = item.preview || item.source_label || "";
    const title = document.createElement("span");
    title.className = "reader-history-title";
    title.textContent = item.source_label || `Page #${item.id}`;
    const preview = document.createElement("span");
    preview.className = "reader-history-preview";
    preview.textContent = item.preview || "No extracted text yet";
    const meta = document.createElement("span");
    meta.className = "reader-history-meta";
    const status = document.createElement("span");
    status.textContent = item.status || "captured";
    meta.appendChild(status);
    if (Number(item.warning_count || 0) > 0) {
      const warn = document.createElement("span");
      warn.className = "warn";
      warn.textContent = `${item.warning_count} warning${item.warning_count === 1 ? "" : "s"}`;
      meta.appendChild(warn);
    }
    if (item.has_image) {
      const img = document.createElement("span");
      img.textContent = "image saved";
      meta.appendChild(img);
    }
    open.append(title, preview, meta);
    open.addEventListener("click", () => loadReaderExtraction(item.id));
    const del = document.createElement("button");
    del.type = "button";
    del.className = "reader-history-delete";
    del.innerHTML = icon("trash", 13);
    del.title = "Delete saved page";
    del.setAttribute("aria-label", `Delete saved page ${item.id}`);
    del.addEventListener("click", () => deleteReaderExtraction(item.id));
    row.append(open, del);
    els.readerHistory.appendChild(row);
  }
}

function setReaderStatus(message, isError = false) {
  if (!els.readerStatus) return;
  if (!message) {
    els.readerStatus.textContent = "";
    els.readerStatus.classList.add("hidden");
    els.readerStatus.classList.remove("busy", "error");
    return;
  }
  els.readerStatus.textContent = String(message);
  els.readerStatus.classList.toggle("error", Boolean(isError));
  els.readerStatus.classList.toggle("busy", Boolean(state.reader.busy) && !isError);
  els.readerStatus.classList.remove("hidden");
}

function updateReaderModeUi() {
  if (!els.readerMode) return;
  const mode = els.readerMode.value || "explain";
  if (els.readerModeHint) {
    els.readerModeHint.textContent = READER_MODE_HINTS[mode] || READER_MODE_HINTS.explain;
  }
  const asking = mode === "ask";
  if (els.readerQuestionWrap) {
    els.readerQuestionWrap.classList.toggle("hidden", !(asking && state.reader.extraction));
  }
}

function applyReaderZoom() {
  const zoom = Math.max(50, Math.min(300, Number(state.reader.zoom) || 100));
  state.reader.zoom = zoom;
  if (els.readerZoomLevel) els.readerZoomLevel.textContent = `${zoom}%`;
  if (els.readerImage) {
    els.readerImage.style.width = `${zoom}%`;
    els.readerImage.style.maxWidth = zoom <= 100 ? "100%" : "none";
  }
}

function updateReaderControls() {
  if (!els.readerModal) return;
  const busy = Boolean(state.reader.busy);
  const capture = state.reader.capabilities.capture;
  const ocr = state.reader.capabilities.ocr || {};
  const ex = state.reader.extraction;
  els.readerCaptureRegion.disabled = busy || !capture || !capture.region;
  els.readerCaptureFull.disabled = busy || !capture || !capture.fullscreen;
  els.readerImportFile.disabled = busy || !capture;
  els.readerOcr.disabled = busy || !ex;
  els.readerSave.disabled = busy || !ex;
  els.readerSend.disabled = busy || !ex || !els.readerMarkdown.value.trim();
  els.readerMode.disabled = busy || !ex;
  const asking = els.readerMode && els.readerMode.value === "ask";
  els.readerQuestion.disabled = busy || !ex || !asking;
  if (els.readerZoomOut) {
    els.readerZoomOut.disabled = busy || !ex || state.reader.zoom <= 50;
    els.readerZoomIn.disabled = busy || !ex || state.reader.zoom >= 300;
    els.readerZoomReset.disabled = busy || !ex || state.reader.zoom === 100;
  }
  els.readerDrop.classList.toggle("disabled", busy);
  if (!ocr.available) els.readerOcr.title = ocr.reason || "Local OCR not installed";
  else els.readerOcr.title = "Run local CPU OCR on the previewed image";
  updateReaderModeUi();
}

function setReaderBusy(busy, message, isError = false) {
  state.reader.busy = Boolean(busy);
  if (message !== undefined) setReaderStatus(message, isError);
  if (els.readerStatus) {
    els.readerStatus.classList.toggle("busy", state.reader.busy && !isError);
  }
  updateReaderControls();
  if (NEW_UI) updateAssistantVisuals();
}

function renderReaderPreview() {
  if (!els.readerPreview) return;
  els.readerPreview.innerHTML = renderMarkdown(els.readerMarkdown.value || "");
}

function renderReader() {
  if (!els.readerModal) return;
  renderReaderCapabilities();
  const ex = state.reader.extraction;
  if (!ex) {
    els.readerEmpty.classList.remove("hidden");
    els.readerPreviewWrap.classList.add("hidden");
    els.readerEditorWrap.classList.add("hidden");
    els.readerSendRow.classList.add("hidden");
    renderReaderHistory();
    updateReaderControls();
    return;
  }
  els.readerEmpty.classList.add("hidden");
  if (ex.image_data_url) {
    els.readerImage.src = ex.image_data_url;
    els.readerPreviewWrap.classList.remove("hidden");
  } else {
    els.readerImage.removeAttribute("src");
    els.readerPreviewWrap.classList.add("hidden");
  }
  els.readerEditorWrap.classList.remove("hidden");
  els.readerSendRow.classList.remove("hidden");
  const engineText = ex.ocr_engine
    ? `OCR: ${ex.ocr_engine}${ex.ocr_version ? ` ${ex.ocr_version}` : ""}`
    : "OCR not run yet";
  const dimensions = ex.width && ex.height ? `${ex.width}×${ex.height} · ` : "";
  els.readerMeta.textContent = `${ex.source_label || "Page"} · ${ex.status || "captured"} · ${dimensions}${engineText}`;
  const warnings = Array.isArray(ex.warnings) ? ex.warnings : [];
  els.readerWarnings.replaceChildren();
  if (warnings.length) {
    els.readerWarnings.classList.remove("hidden");
    for (const warning of warnings) {
      const line = document.createElement("div");
      line.className = "reader-warning-row";
      const confidence =
        typeof warning.confidence === "number"
          ? ` (${Math.round(warning.confidence * 100)}%)`
          : "";
      const text = document.createElement("span");
      text.textContent = `${warning.message}${confidence}${warning.snippet ? ` · ${warning.snippet}` : ""}`;
      const mark = document.createElement("span");
      mark.innerHTML = icon("alert", 12);
      line.append(mark, text);
      els.readerWarnings.appendChild(line);
    }
  } else {
    els.readerWarnings.classList.add("hidden");
  }
  applyReaderZoom();
  renderReaderPreview();
  renderReaderHistory();
  updateReaderControls();
}

function setReaderExtraction(extraction, { preserveEditor = false } = {}) {
  const previousId = state.reader.extraction ? state.reader.extraction.id : null;
  state.reader.extraction = extraction || null;
  if (extraction && !(preserveEditor && previousId === extraction.id)) {
    els.readerMarkdown.value = extraction.markdown || "";
  }
  if (!extraction || previousId !== extraction.id) {
    state.reader.zoom = 100;
  }
  renderReader();
}

function openReader() {
  if (NEW_UI) {
    els.readerModal?.classList.remove("hidden");
    setView("reader");
  } else {
    openModal(els.readerModal);
  }
  state.reader.open = true;
  renderReader();
  if (!NEW_UI) {
    // legacy modal reader loads state below
  }
  return (async () => {
    try {
      const reader = await apiCall("reader_state");
      applyReaderState(reader);
      renderReader();
    } catch (error) {
      setReaderStatus(`Could not load Reader state: ${error.message}`, true);
    }
    if (els.readerMarkdown && state.reader.extraction) els.readerMarkdown.focus();
  })();
}

function handleReaderCaptureResult(data, message) {
  if (data && data.reader) applyReaderState(data.reader);
  if (data && data.cancelled) {
    setReaderStatus("Action cancelled.");
    return;
  }
  const extraction = extractionFromResult(data);
  if (!extraction) {
    setReaderStatus("No page was captured or imported.", true);
    return;
  }
  setReaderExtraction(extraction);
  setReaderStatus(message);
}

async function readerCapture(kind) {
  if (state.reader.busy) return;
  setReaderBusy(true, kind === "region" ? "Select a region on screen…" : "Capturing the screen…");
  try {
    const data =
      kind === "region"
        ? await apiCall("reader_capture_page", true)
        : await apiCall("reader_capture_fullscreen");
    state.reader.busy = false;
    handleReaderCaptureResult(
      data,
      "Preview ready locally. Nothing has been uploaded — run OCR or edit the text before sending.",
    );
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Capture failed: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function readerImportImageFile() {
  if (state.reader.busy) return;
  setReaderBusy(true, "Choose an image file…");
  try {
    const data = await apiCall("reader_import_image_file");
    state.reader.busy = false;
    if (data && data.cancelled) {
      setReaderStatus("Import cancelled.");
      return;
    }
    handleReaderCaptureResult(
      data,
      "Image imported locally. Preview it before running OCR or sending.",
    );
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Import failed: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

function readFileAsDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(new Error("Could not read the selected image."));
    reader.readAsDataURL(file);
  });
}

async function readerImportFileObject(file, sourceKind) {
  if (!file || !file.type || !file.type.startsWith("image/")) {
    setReaderStatus("That file is not a supported image (use PNG, JPEG, WEBP, or BMP).", true);
    return;
  }
  if (state.reader.busy) return;
  setReaderBusy(true, sourceKind === "clipboard" ? "Importing clipboard image…" : "Importing image…");
  try {
    const dataUrl = await readFileAsDataUrl(file);
    const data = await apiCall(
      "reader_import_image_data_url",
      dataUrl,
      sourceKind === "clipboard" ? null : file.name || null,
      sourceKind,
    );
    state.reader.busy = false;
    handleReaderCaptureResult(
      data,
      sourceKind === "clipboard"
        ? "Clipboard image imported locally. Preview it before OCR or sending."
        : "Image imported locally. Preview it before OCR or sending.",
    );
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Import failed: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function runReaderOcr() {
  const ex = state.reader.extraction;
  if (!ex || state.reader.busy) return;
  const ocr = state.reader.capabilities.ocr || {};
  if (!ocr.available) {
    setReaderStatus(`Local OCR is unavailable: ${ocr.reason || "install the OCR extra."}`, true);
    return;
  }
  setReaderBusy(true, "Running local CPU OCR (text + LaTeX). This can take a little while…");
  try {
    const markdown = els.readerMarkdown.value;
    if (markdown !== (ex.markdown || "")) {
      await apiCall("reader_update_markdown", ex.id, markdown);
    }
    const data = await apiCall("reader_run_ocr", ex.id);
    if (data && data.reader) applyReaderState(data.reader);
    const extraction = extractionFromResult(data);
    state.reader.busy = false;
    if (extraction) setReaderExtraction(extraction);
    setReaderStatus(
      "OCR complete. Review uncertain symbols and edit the text or LaTeX before sending.",
    );
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`OCR failed: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function saveReaderPage() {
  const ex = state.reader.extraction;
  if (!ex || state.reader.busy) return false;
  setReaderBusy(true, "Saving page locally…");
  try {
    const data = await apiCall("reader_save_extraction", ex.id, els.readerMarkdown.value);
    if (data && data.reader) applyReaderState(data.reader);
    const extraction = extractionFromResult(data);
    state.reader.busy = false;
    if (extraction) setReaderExtraction(extraction, { preserveEditor: true });
    setReaderStatus("Page text, warnings, and image saved locally.");
    showToast("Page saved locally.");
    return true;
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Save failed: ${error.message}`, true);
    return false;
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function loadReaderExtraction(id) {
  if (state.reader.busy) return;
  setReaderBusy(true, `Opening saved page #${id}…`);
  try {
    const extraction = await apiCall("reader_get_extraction", id);
    state.reader.busy = false;
    if (extraction) {
      setReaderExtraction(extraction);
      setReaderStatus(`Reopened saved page #${id}.`);
    }
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Could not open page: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function deleteReaderExtraction(id) {
  if (state.reader.busy) return;
  const confirmed = window.confirm(
    `Delete saved page #${id} and its local image? This cannot be undone.`,
  );
  if (!confirmed) return;
  setReaderBusy(true, `Deleting saved page #${id}…`);
  try {
    const result = await apiCall("reader_delete_extraction", id);
    if (result && result.reader) applyReaderState(result.reader);
    if (state.reader.extraction && state.reader.extraction.id === id) {
      setReaderExtraction(null);
    }
    state.reader.busy = false;
    setReaderStatus(`Deleted saved page #${id}.`);
    showToast("Saved page deleted.");
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Delete failed: ${error.message}`, true);
  } finally {
    state.reader.busy = false;
    updateReaderControls();
  }
}

async function sendReaderToChat() {
  const ex = state.reader.extraction;
  if (!ex) return;
  if (!state.ready || state.streaming) {
    setReaderStatus("Stop the current reply before sending a page.", true);
    return;
  }
  if (state.reader.busy) return;
  const markdown = els.readerMarkdown.value.trim();
  const mode = els.readerMode.value || "explain";
  const question = els.readerQuestion.value.trim();
  if (!markdown) {
    setReaderStatus("Run OCR or type extracted text before sending.", true);
    return;
  }
  if (mode === "ask" && !question) {
    setReaderStatus("Ask mode needs a question about this page.", true);
    els.readerQuestion.focus();
    return;
  }
  setReaderBusy(true, "Preparing page context for the conversation…");
  try {
    const updated = await apiCall("reader_update_markdown", ex.id, markdown);
    if (updated && updated.reader) applyReaderState(updated.reader);
    const updatedEx = extractionFromResult(updated);
    if (updatedEx) state.reader.extraction = updatedEx;
  } catch (error) {
    state.reader.busy = false;
    setReaderStatus(`Could not update page text: ${error.message}`, true);
    return;
  }
  state.reader.busy = false;
  updateReaderControls();
  if (NEW_UI) setView("chat");
  else {
    closeModal(els.readerModal);
    state.reader.open = false;
  }

  const userContent =
    mode === "ask"
      ? `${markdown}\n\n---\n\nUser question about this page:\n${question}`
      : markdown;
  clearTransientTurnState();
  const userMessage = {
    key: nextKey(),
    id: null,
    role: "user",
    content: userContent,
    created_at: new Date().toISOString(),
    source: { kind: `extraction:${mode}`, label: ex.source_label, extraction_id: ex.id },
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
    const result = await apiCall(
      "reader_send_extraction",
      ex.id,
      mode,
      mode === "ask" ? question : null,
    );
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
    state.notices.push({ key: nextKey(), text: `Error: ${error.message}`, error: true });
    renderAll(true);
    if (NEW_UI) {
      openReader();
    } else {
      openModal(els.readerModal);
      state.reader.open = true;
      renderReader();
    }
    setReaderStatus(`Could not send page: ${error.message}`, true);
  }
}

const NEW_UI = Boolean(document.getElementById("view-home"));

function injectStaticIcons() {
  document.querySelectorAll("[data-icon]").forEach((el) => {
    if (!el.innerHTML.trim()) {
      el.innerHTML = icon(el.dataset.icon || "alert", Number(el.dataset.size) || 16);
    }
  });
  const buttonIcons = {
    "btn-sidebar": ["panel", 16],
    "btn-compact": ["compact", 15],
    "btn-pin": ["pin", 15],
    "btn-settings-top": ["settings", 15],
    "btn-settings": ["settings", 15],
    "btn-chat-rename": ["edit", 15],
    "btn-chat-delete": ["trash", 15],
    "btn-new-chat": ["plus", 15],
    "compact-settings": ["settings", 15],
    "btn-expand": ["expand", 15],
    "voice-close": ["close", 16],
  };
  for (const [id, [name, size]] of Object.entries(buttonIcons)) {
    const el = $(id);
    if (el && !el.innerHTML.trim()) el.innerHTML = icon(name, size);
  }
}

function configureNewUiChrome() {
  if (!NEW_UI) return;
  injectStaticIcons();
  document.querySelectorAll(".mascot").forEach((el) => {
    if (!el.querySelector(".mascot-svg")) mountMascot(el, { state: "idle" });
  });
  // Voice and compact views are optional unfinished additions; keep them hidden
  // until fully wired so no visible control is inert.
  for (const id of [
    "btn-voice",
    "home-mic",
    "btn-compact",
    "compact-view",
    "voice-view",
    "speech-bar",
    "settings-compact",
  ]) {
    const el = $(id);
    if (el) el.classList.add("hidden");
  }
  const voiceToggle = $("settings-voice-enabled");
  if (voiceToggle) {
    const section = voiceToggle.closest(".settings-section");
    if (section) section.classList.add("hidden");
  }
  const voiceRow = $("home-voice-status");
  if (voiceRow) {
    const row = voiceRow.closest(".system-row");
    if (row) row.classList.add("hidden");
  }
}

function updateNavCounts() {
  if (!NEW_UI) return;
  const chatCount = $("nav-chat-count");
  if (chatCount) chatCount.textContent = state.conversations.length ? String(state.conversations.length) : "";
  const libCount = $("nav-library-count");
  if (libCount) {
    const count = state.reader.extractions.length;
    libCount.textContent = count ? String(count) : "";
  }
}

function currentAssistantState() {
  if (!state.ready) return "offline";
  if (state.streaming) return "thinking";
  if (state.reader.busy) return "working";
  if (state.connection.status === "error") return "error";
  return "idle";
}

function updateAssistantVisuals() {
  if (!NEW_UI) return;
  const key = currentAssistantState();
  const meta = MASCOT_META[key] || MASCOT_META.idle;
  document.querySelectorAll(".mascot").forEach((el) => setMascotState(el, key));
  const titlebarState = $("titlebar-state");
  if (titlebarState) titlebarState.dataset.state = key;
  const titlebarDot = $("titlebar-state-dot");
  if (titlebarDot) titlebarDot.className = `state-dot ${key}`;
  const titlebarLabel = $("titlebar-state-label");
  if (titlebarLabel) titlebarLabel.textContent = meta.label;
  const homeLabel = $("home-state-label");
  if (homeLabel) homeLabel.textContent = meta.label;
  const homeDetail = $("home-state-detail");
  if (homeDetail) homeDetail.textContent = meta.short;
  const compactLabel = $("compact-state-label");
  if (compactLabel) compactLabel.dataset.state = key;
}

function platformLabel() {
  const platform = state.platform || {};
  const env = platform.environment_label || platform.platform || "Desktop";
  const backend = platform.desktop_backend || platform.backend_label || "";
  return backend && !String(backend).toLowerCase().includes(String(env).toLowerCase())
    ? `${env} · ${backend}`
    : backend || env;
}

function renderHome() {
  if (!NEW_UI) return;
  const hour = new Date().getHours();
  const greeting = hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
  const greetingEl = $("home-greeting");
  if (greetingEl) greetingEl.textContent = greeting;
  const model = state.model || state.settings.model || "";
  const setText = (id, text) => {
    const el = $(id);
    if (el) el.textContent = text;
  };
  setText("home-model", model);
  setText("home-model-chip", model);
  setText("home-provider", state.settings.provider || "unknown");
  setText("home-platform", platformLabel());
  setText("home-platform-chip", platformLabel());
  const ocr = state.reader.capabilities.ocr || {};
  const homeOcr = $("home-ocr-status");
  if (homeOcr) {
    homeOcr.textContent = ocr.available
      ? `${ocr.engine || "OCR"}${ocr.version ? ` ${ocr.version}` : ""} · CPU`
      : "Not installed (optional extra)";
    homeOcr.title = ocr.reason || "";
  }
  const recent = $("home-recent-conversations");
  if (recent) {
    recent.replaceChildren();
    const chats = state.conversations.slice(0, 5);
    if (!chats.length) {
      const empty = document.createElement("div");
      empty.className = "recent-empty";
      empty.textContent = "No conversations yet. Ask something above to begin.";
      recent.appendChild(empty);
    } else {
      for (const conversation of chats) {
        const item = document.createElement("button");
        item.type = "button";
        item.className = "recent-item";
        const main = document.createElement("span");
        main.className = "recent-main";
        const title = document.createElement("span");
        title.className = "recent-title";
        title.textContent = conversation.title || "(untitled)";
        const meta = document.createElement("span");
        meta.className = "recent-meta";
        const count = Number(conversation.message_count || 0);
        const when = formatTime(conversation.updated_at);
        meta.textContent = `${count} message${count === 1 ? "" : "s"}${when ? ` · ${when}` : ""}`;
        main.append(title, meta);
        item.append(main);
        item.addEventListener("click", () => {
          switchConversation(conversation.id);
          setView("chat");
        });
        recent.appendChild(item);
      }
    }
  }
  updateNavCounts();
  updateAssistantVisuals();
}

function renderLibrary() {
  if (!NEW_UI) return;
  const list = $("library-list");
  if (!list) return;
  const searchInput = $("library-search");
  const query = (searchInput ? searchInput.value : "").trim().toLowerCase();
  const entries = state.reader.extractions.filter((item) => {
    if (!query) return true;
    return (
      String(item.source_label || "").toLowerCase().includes(query) ||
      String(item.preview || "").toLowerCase().includes(query)
    );
  });
  const countEl = $("library-count");
  if (countEl) {
    countEl.textContent = entries.length
      ? `${entries.length} saved page${entries.length === 1 ? "" : "s"}`
      : "";
  }
  const empty = $("library-empty");
  if (empty) empty.classList.toggle("hidden", entries.length > 0);
  list.replaceChildren();
  for (const item of entries) {
    const card = document.createElement("article");
    card.className = "library-card";
    const head = document.createElement("div");
    head.className = "library-card-head";
    const title = document.createElement("div");
    title.className = "library-card-title";
    title.textContent = item.source_label || `Page #${item.id}`;
    head.appendChild(title);
    const meta = document.createElement("div");
    meta.className = "library-card-meta";
    const bits = [item.status || "captured"];
    if (item.ocr_engine) bits.push(`${item.ocr_engine}${item.ocr_version ? ` ${item.ocr_version}` : ""}`);
    if (Number(item.warning_count || 0) > 0) {
      bits.push(`${item.warning_count} warning${item.warning_count === 1 ? "" : "s"}`);
    }
    if (item.has_image) bits.push("image saved");
    meta.textContent = bits.join(" · ");
    const preview = document.createElement("p");
    preview.className = "library-card-preview";
    preview.textContent = item.preview || "No extracted text yet.";
    const actions = document.createElement("div");
    actions.className = "library-card-actions";
    const open = document.createElement("button");
    open.type = "button";
    open.className = "btn-secondary";
    open.textContent = "Open";
    open.addEventListener("click", () => openSavedPage(item.id));
    const del = document.createElement("button");
    del.type = "button";
    del.className = "icon-btn danger";
    del.title = "Delete saved page";
    del.setAttribute("aria-label", `Delete saved page ${item.id}`);
    del.innerHTML = icon("trash", 15);
    del.addEventListener("click", () => deleteReaderExtraction(item.id));
    actions.append(open, del);
    card.append(head, meta, preview, actions);
    list.appendChild(card);
  }
  updateNavCounts();
}

async function openSavedPage(id) {
  await loadReaderExtraction(id);
  setView("reader");
}

function setView(view) {
  if (!NEW_UI) return;
  const target = $(`view-${view}`);
  if (!target) return;
  document.querySelectorAll("#main > .view").forEach((section) => {
    section.classList.toggle("hidden", section !== target);
  });
  const app = $("app");
  if (app) app.dataset.view = view;
  state.view = view;
  state.reader.open = view === "reader";
  document.querySelectorAll(".nav-item[data-nav]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.nav === view);
  });
  const sidebar = $("sidebar");
  if (sidebar) sidebar.classList.remove("open");
  const appEl = $("app");
  if (appEl) appEl.classList.remove("sidebar-open");
  const scrim = $("sidebar-scrim");
  if (scrim) scrim.classList.add("hidden");
  if (view === "home") renderHome();
  if (view === "library") renderLibrary();
  if (view === "settings") {
    populateSettings();
    renderSettingsConnection();
  }
  if (view === "reader") renderReader();
  if (view === "chat") {
    renderSidebar();
    renderMessages(false);
    renderComposerState();
  }
  renderHeader();
  updateAssistantVisuals();
}

function bindNewUiEvents() {
  if (!NEW_UI) return;
  document.querySelectorAll("[data-nav]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.dataset.nav;
      if (target === "reader") openReader();
      else if (["home", "chat", "library", "settings"].includes(target)) setView(target);
    });
  });
  const sidebarToggle = $("btn-sidebar");
  if (sidebarToggle) {
    sidebarToggle.addEventListener("click", () => {
      const isOpen = $("app")?.classList.toggle("sidebar-open");
      $("sidebar-scrim")?.classList.toggle("hidden", !isOpen);
    });
  }
  $("sidebar-scrim")?.addEventListener("click", () => {
    $("sidebar")?.classList.remove("open");
    $("app")?.classList.remove("sidebar-open");
    $("sidebar-scrim")?.classList.add("hidden");
  });
  const homeInput = $("home-input");
  const resizeHomeInput = () => {
    if (!homeInput) return;
    homeInput.style.height = "auto";
    homeInput.style.height = `${Math.min(homeInput.scrollHeight, 140)}px`;
  };
  const sendFromHome = () => {
    if (!homeInput) return;
    const text = homeInput.value.trim();
    if (!text) return;
    homeInput.value = "";
    resizeHomeInput();
    els.input.value = text;
    autoResizeInput();
    setView("chat");
    sendCurrentMessage();
  };
  if (homeInput) {
    homeInput.addEventListener("input", resizeHomeInput);
    homeInput.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        sendFromHome();
      }
    });
  }
  $("home-send")?.addEventListener("click", sendFromHome);
  $("home-test-connection")?.addEventListener("click", () => {
    testProviderConnection();
  });
  $("home-reader")?.addEventListener("click", () => {
    openReader();
  });
  $("reader-library-btn")?.addEventListener("click", () => setView("library"));
  const librarySearch = $("library-search");
  if (librarySearch) {
    librarySearch.addEventListener("input", () => renderLibrary());
  }
  const handleActionClick = (event) => {
    const actionEl = event.target.closest("[data-action]");
    if (!actionEl) return;
    const action = actionEl.dataset.action;
    if (action === "open-reader") {
      event.preventDefault();
      openReader();
    } else if (action === "capture-screen") {
      event.preventDefault();
      openReader().then(() => readerCapture("region"));
    } else if (action === "focus-command") {
      event.preventDefault();
      if (homeInput) {
        homeInput.focus();
        homeInput.select();
      }
    } else if (action === "open-recent") {
      event.preventDefault();
      const latest = state.conversations[0];
      if (latest) {
        switchConversation(latest.id);
        setView("chat");
      } else {
        homeInput?.focus();
      }
    }
  };
  $("view-home")?.addEventListener("click", (event) => {
    const prompt = event.target.closest("[data-prompt]");
    if (prompt && homeInput) {
      homeInput.value = prompt.dataset.prompt || "";
      resizeHomeInput();
      homeInput.focus();
      const end = homeInput.value.length;
      homeInput.setSelectionRange(end, end);
      return;
    }
    handleActionClick(event);
  });
  $("btn-chat-rename")?.addEventListener("click", () => {
    if (state.activeConversation) openRenameModal(state.activeConversation.id);
    else showToast("Start a conversation before renaming it.", true);
  });
  $("btn-chat-delete")?.addEventListener("click", () => {
    if (state.activeConversation) openDeleteModal(state.activeConversation.id);
    else showToast("No conversation selected.", true);
  });
  $("settings-save-top")?.addEventListener("click", () => {
    savePreferences();
  });
  const viewChat = $("view-chat");
  if (viewChat) {
    viewChat.addEventListener("click", (event) => {
      if (handleCopyAction(event)) return;
      const prompt = event.target.closest("[data-prompt]");
      if (prompt) {
        els.input.value = prompt.dataset.prompt || "";
        autoResizeInput();
        els.input.focus();
        const length = els.input.value.length;
        els.input.setSelectionRange(length, length);
        return;
      }
      const action = event.target.closest("[data-action]");
      if (action && action.dataset.action === "open-reader") {
        event.preventDefault();
        openReader();
      }
    });
  }
}

function bindEvents() {
  els.btnNewChat.addEventListener("click", () => {
    newConversation();
  });
  els.conversationSearch.addEventListener("input", scheduleConversationSearch);
  els.conversationSearch.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      els.conversationSearch.value = "";
      scheduleConversationSearch();
      els.conversationSearch.blur();
    }
  });
  els.btnSettings.addEventListener("click", openSettings);
  els.btnSettingsTop.addEventListener("click", openSettings);
  els.connectionStatus.addEventListener("click", openSettings);
  els.settingsTestConnection.addEventListener("click", () => {
    testProviderConnection();
  });
  els.settingsRefreshModels.addEventListener("click", () => {
    discoverModels(els.settingsModelStatus);
  });
  els.modelRefresh.addEventListener("click", () => {
    discoverModels(els.modelDiscoveryStatus);
  });
  els.btnPin.addEventListener("click", () => {
    toggleAlwaysOnTop();
  });
  els.settingsSave.addEventListener("click", () => {
    savePreferences();
  });
  els.settingsChangeModel.addEventListener("click", () => {
    if (!NEW_UI) closeModal(els.settingsModal);
    openModelModal();
  });
  els.btnReader?.addEventListener("click", () => {
    openReader();
  });
  els.btnCapture.addEventListener("click", () => {
    openReader();
  });
  els.btnAttach.addEventListener("click", () => {
    openReader();
  });
  els.readerCaptureRegion.addEventListener("click", () => {
    readerCapture("region");
  });
  els.readerCaptureFull.addEventListener("click", () => {
    readerCapture("fullscreen");
  });
  els.readerImportFile.addEventListener("click", () => {
    readerImportImageFile();
  });
  els.readerDrop.addEventListener("click", () => {
    readerImportImageFile();
  });
  els.readerDrop.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      readerImportImageFile();
    }
  });
  els.readerDrop.addEventListener("dragover", (event) => {
    event.preventDefault();
    els.readerDrop.classList.add("dragover");
  });
  els.readerDrop.addEventListener("dragleave", () => {
    els.readerDrop.classList.remove("dragover");
  });
  els.readerDrop.addEventListener("drop", (event) => {
    event.preventDefault();
    els.readerDrop.classList.remove("dragover");
    const files = event.dataTransfer ? event.dataTransfer.files : null;
    if (files && files.length) {
      readerImportFileObject(files[0], "image_file");
    }
  });
  document.addEventListener("paste", (event) => {
    if (!state.reader.open || state.reader.busy) return;
    const data = event.clipboardData;
    if (!data || !data.items) return;
    for (const item of Array.from(data.items)) {
      if (item.type && item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          readerImportFileObject(file, "clipboard");
          break;
        }
      }
    }
  });
  els.readerOcr.addEventListener("click", () => {
    runReaderOcr();
  });
  els.readerSave.addEventListener("click", () => {
    saveReaderPage();
  });
  els.readerSend.addEventListener("click", () => {
    sendReaderToChat();
  });
  els.readerZoomOut.addEventListener("click", () => {
    state.reader.zoom -= 25;
    applyReaderZoom();
    updateReaderControls();
  });
  els.readerZoomIn.addEventListener("click", () => {
    state.reader.zoom += 25;
    applyReaderZoom();
    updateReaderControls();
  });
  els.readerZoomReset.addEventListener("click", () => {
    state.reader.zoom = 100;
    applyReaderZoom();
    updateReaderControls();
  });
  els.readerImage.addEventListener("dblclick", () => {
    state.reader.zoom = state.reader.zoom === 100 ? 150 : 100;
    applyReaderZoom();
    updateReaderControls();
  });
  els.readerMarkdown.addEventListener("input", () => {
    if (state.reader.extraction) {
      state.reader.extraction.markdown = els.readerMarkdown.value;
    }
    renderReaderPreview();
    updateReaderControls();
  });
  els.readerMode.addEventListener("change", () => {
    updateReaderControls();
    if (els.readerMode.value === "ask") {
      els.readerQuestion.focus();
    }
  });
  els.readerPreview.addEventListener("click", (event) => {
    if (handleCopyAction(event)) return;
    const link = event.target.closest("a[data-external-link]");
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href") || "";
    apiCall("open_external", href).catch((error) => {
      showToast(error.message || "Could not open link.", true);
    });
  });
  els.emptyState.addEventListener("click", (event) => {
    const readerAction = event.target.closest('[data-action="open-reader"]');
    if (readerAction) {
      openReader();
      return;
    }
    const prompt = event.target.closest("[data-prompt]");
    if (prompt) {
      els.input.value = prompt.dataset.prompt || "";
      autoResizeInput();
      if (NEW_UI) {
        els.input.focus();
        const end = els.input.value.length;
        els.input.setSelectionRange(end, end);
      } else {
        sendCurrentMessage();
      }
    }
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
    if (handleCopyAction(event)) return;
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
    } else if (
      (event.ctrlKey || event.metaKey) &&
      event.shiftKey &&
      event.key.toLowerCase() === "r"
    ) {
      event.preventDefault();
      openReader();
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      if (activeModal()) closeAllModals();
      els.conversationSearch.focus();
      els.conversationSearch.select();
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
  configureNewUiChrome();
  bindEvents();
  bindNewUiEvents();
  autoResizeInput();
  try {
    await waitForApi();
    const data = await apiCall("bootstrap");
    state.ready = true;
    applyBootstrap(data);
    if (NEW_UI) {
      setView("home");
      $("home-input")?.focus();
    } else {
      els.input.focus();
    }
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
