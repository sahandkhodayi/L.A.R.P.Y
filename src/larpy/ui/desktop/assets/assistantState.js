// Deterministic assistant UI state machine (pure, no DOM).

export const ASSISTANT_STATES = Object.freeze([
  "offline",
  "idle",
  "listening",
  "thinking",
  "speaking",
  "working",
  "error",
]);

export const ASSISTANT_STATE_META = Object.freeze({
  offline: {
    label: "Offline",
    detail: "Model or backend unavailable",
  },
  idle: {
    label: "Idle",
    detail: "Calm and ready",
  },
  listening: {
    label: "Listening",
    detail: "Microphone active",
  },
  thinking: {
    label: "Thinking",
    detail: "Processing your request",
  },
  speaking: {
    label: "Speaking",
    detail: "Reading the reply aloud",
  },
  working: {
    label: "Working",
    detail: "Local task in progress",
  },
  error: {
    label: "Needs attention",
    detail: "Something needs attention",
  },
});

/**
 * Derive the visible companion state from application signals.
 * Priority is intentional: explicit input/output activity wins over passive
 * connection state, while an unready backend is always offline.
 */
export function deriveAssistantState({
  ready = false,
  startupError = null,
  streaming = false,
  voiceState = "idle",
  ttsState = "idle",
  readerBusy = false,
  connectionStatus = "idle",
  error = false,
} = {}) {
  if (!ready || startupError) return "offline";
  if (voiceState === "listening") return "listening";
  if (streaming || voiceState === "transcribing" || voiceState === "thinking") {
    return "thinking";
  }
  if (ttsState === "speaking" || voiceState === "speaking") return "speaking";
  if (readerBusy) return "working";
  if (connectionStatus === "error") return "offline";
  if (error || voiceState === "permission-required" || voiceState === "error") {
    return "error";
  }
  return "idle";
}

export function assistantStateMeta(state) {
  return ASSISTANT_STATE_META[state] || ASSISTANT_STATE_META.idle;
}
