// L.A.R.P.Y. companion mascot — original vector character with expressive states.

export const MASCOT_STATES = Object.freeze([
  "idle",
  "listening",
  "thinking",
  "speaking",
  "working",
  "error",
  "offline",
]);

export const MASCOT_META = Object.freeze({
  idle: {
    label: "Idle",
    short: "Calm and ready",
    description: "L.A.R.P.Y. is calm and ready when you are.",
  },
  listening: {
    label: "Listening",
    short: "Listening to you",
    description: "Microphone is active only while you are speaking.",
  },
  thinking: {
    label: "Thinking",
    short: "Processing your request",
    description: "Working through your request with the configured model.",
  },
  speaking: {
    label: "Speaking",
    short: "Reading aloud",
    description: "Speaking the reply through your system voice.",
  },
  working: {
    label: "Working",
    short: "Working on a task",
    description: "Capturing, reading, or processing locally.",
  },
  error: {
    label: "Needs attention",
    short: "Something needs attention",
    description: "The last action did not complete. Details are shown in the workspace.",
  },
  offline: {
    label: "Offline",
    short: "Model or backend unavailable",
    description: "L.A.R.P.Y. cannot reach the backend or model right now.",
  },
});

export function normalizeMascotState(value) {
  return MASCOT_STATES.includes(value) ? value : "idle";
}

export function mascotMarkup() {
  return `
<svg class="mascot-svg" viewBox="0 0 160 160" aria-hidden="true" focusable="false">
  <ellipse class="mascot-shadow" cx="80" cy="141" rx="33" ry="6.5" />
  <g class="mascot-listen-rings">
    <circle cx="80" cy="80" r="55" />
    <circle cx="80" cy="80" r="67" />
  </g>
  <g class="mascot-orbit">
    <circle class="mascot-orbit-ring" cx="80" cy="80" r="64" />
    <circle class="mascot-orbit-dot" cx="80" cy="16" r="3.6" />
  </g>
  <g class="mascot-float">
    <rect class="mascot-fin fin-left" x="18" y="66" width="16" height="29" rx="8" />
    <rect class="mascot-fin fin-right" x="126" y="66" width="16" height="29" rx="8" />
    <path class="mascot-stem" d="M80 21 V28" />
    <path class="mascot-crest" d="M80 5 L87 13 L80 21 L73 13 Z" />
    <path class="mascot-shell" d="M80 27 C97 27 112 34 121 48 C129 60 134 74 133 88 C132 105 121 118 104 127 C96 131 88 134 80 134 C72 134 64 131 56 127 C39 118 28 105 27 88 C26 74 31 60 39 48 C48 34 63 27 80 27 Z" />
    <path class="mascot-sheen" d="M51 43 C62 34 73 32 86 33 C75 36 64 42 57 52 C52 60 48 69 46 79 C43 65 45 50 51 43 Z" />
    <rect class="mascot-visor" x="42" y="60" width="76" height="35" rx="17.5" />
    <rect class="mascot-visor-edge" x="42" y="60" width="76" height="35" rx="17.5" />
    <g class="mascot-eyes">
      <rect class="mascot-eye eye-left" x="61" y="71" width="8" height="13" rx="4" />
      <rect class="mascot-eye eye-right" x="91" y="71" width="8" height="13" rx="4" />
    </g>
    <line class="mascot-scan" x1="50" y1="68" x2="50" y2="87" />
    <g class="mascot-voice-bars">
      <rect x="66" y="112" width="4" height="8" rx="2" />
      <rect x="73.5" y="108" width="4" height="14" rx="2" />
      <rect x="81" y="105" width="4" height="20" rx="2" />
      <rect x="88.5" y="109" width="4" height="13" rx="2" />
    </g>
    <rect class="mascot-core" x="68" y="115" width="24" height="4" rx="2" />
  </g>
</svg>`;
}

export function setMascotState(element, state) {
  if (!element) return "idle";
  const normalized = normalizeMascotState(state);
  element.dataset.state = normalized;
  const meta = MASCOT_META[normalized];
  element.setAttribute("aria-label", `L.A.R.P.Y. companion: ${meta.label.toLowerCase()} — ${meta.short}.`);
  return normalized;
}

export function mountMascot(element, { state = "idle" } = {}) {
  if (!element) return null;
  element.classList.add("mascot");
  element.innerHTML = mascotMarkup();
  setMascotState(element, state);
  return element;
}
