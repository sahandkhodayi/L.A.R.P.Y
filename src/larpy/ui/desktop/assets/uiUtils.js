// Shared formatting and small DOM/browser helpers for the desktop UI.

export function formatTime(iso, withDate = false) {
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
  const options =
    date.getFullYear() === now.getFullYear()
      ? { month: "short", day: "numeric" }
      : { year: "numeric", month: "short", day: "numeric" };
  const day = date.toLocaleDateString([], options);
  return withDate ? `${day} ${time}` : day;
}

export function modelDisplayName(model) {
  return String(model || "") || "(no model)";
}

export function capabilitiesLabel(caps = {}) {
  const parts = [];
  parts.push(caps.supports_streaming ? "streaming" : "non-streaming");
  parts.push(caps.supports_vision ? "vision" : "text-only");
  parts.push(caps.supports_reasoning ? "reasoning" : "reasoning unsupported");
  return parts.join(" · ");
}

export async function copyText(value) {
  const text = String(value ?? "");
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return;
    }
  } catch {
    /* fall back to execCommand below */
  }
  const helper = document.createElement("textarea");
  helper.value = text;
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

export function readFileAsDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(new Error("Could not read the selected image."));
    reader.readAsDataURL(file);
  });
}

export function truncate(value, max = 80) {
  const text = String(value ?? "");
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}
