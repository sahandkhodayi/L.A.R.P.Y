// Pure DOM builders for conversation lists, message bubbles, and notices.

import { icon } from "./icons.js";
import { renderMarkdown } from "./markdown.js";

export function sourceModeLabel(source) {
  if (!source) return "page";
  const kind = String(source.kind || "extraction");
  return kind.includes(":") ? kind.split(":")[1].replaceAll("_", " ") : "page";
}

export function buildConversationItem(conversation, activeId, { formatTime }) {
  const item = document.createElement("div");
  item.className = "conversation-item";
  item.dataset.id = String(conversation.id);
  item.setAttribute("role", "button");
  item.setAttribute("tabindex", "0");
  item.title = conversation.title;
  if (conversation.id === activeId) {
    item.classList.add("active");
    item.setAttribute("aria-current", "true");
  }

  const main = document.createElement("div");
  main.className = "conv-main";
  const title = document.createElement("span");
  title.className = "conv-title";
  title.textContent = conversation.title || "(untitled)";
  const meta = document.createElement("span");
  meta.className = "conv-meta";
  const count = Number(conversation.message_count || 0);
  const when = formatTime(conversation.updated_at);
  meta.textContent = `${count} message${count === 1 ? "" : "s"}${when ? ` · ${when}` : ""}`;
  main.append(title, meta);

  const actions = document.createElement("div");
  actions.className = "conv-actions";
  const renameBtn = document.createElement("button");
  renameBtn.type = "button";
  renameBtn.className = "conv-action";
  renameBtn.dataset.action = "rename";
  renameBtn.title = "Rename conversation";
  renameBtn.setAttribute("aria-label", "Rename conversation");
  renameBtn.innerHTML = icon("edit", 13);
  const deleteBtn = document.createElement("button");
  deleteBtn.type = "button";
  deleteBtn.className = "conv-action danger";
  deleteBtn.dataset.action = "delete";
  deleteBtn.title = "Delete conversation";
  deleteBtn.setAttribute("aria-label", "Delete conversation");
  deleteBtn.innerHTML = icon("trash", 13);
  actions.append(renameBtn, deleteBtn);

  item.append(main, actions);
  return item;
}

export function buildMessageElement(message, { formatTime }) {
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
  if (message.role === "assistant" && message.content) {
    const speakBtn = document.createElement("button");
    speakBtn.type = "button";
    speakBtn.className = "copy-btn";
    speakBtn.dataset.action = "speak-message";
    speakBtn.title = "Speak this reply";
    speakBtn.setAttribute("aria-label", "Speak this reply");
    speakBtn.innerHTML = `${icon("volume", 12)}<span>Speak</span>`;
    actions.appendChild(speakBtn);
  }
  meta.appendChild(actions);
  article.appendChild(meta);

  const body = document.createElement("div");
  body.className = "message-body";
  const isReaderSource =
    message.role === "user" &&
    message.source &&
    String(message.source.kind || "").startsWith("extraction");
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
        '<span class="thinking-line"><span class="thinking-dots"><i></i><i></i><i></i></span> Thinking…</span>';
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

export function buildNoticeElement(notice) {
  const div = document.createElement("div");
  div.className = `notice${notice.error ? " error" : ""}`;
  div.setAttribute("role", notice.error ? "alert" : "status");
  div.textContent = notice.text;
  return div;
}
