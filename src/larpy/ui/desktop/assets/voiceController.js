// Deterministic push-to-talk voice state machine around a speech input adapter.

export const VOICE_STATES = Object.freeze({
  IDLE: "idle",
  UNSUPPORTED: "unsupported",
  PERMISSION_REQUIRED: "permission-required",
  LISTENING: "listening",
  TRANSCRIBING: "transcribing",
  READY: "ready",
  ERROR: "error",
  CANCELLED: "cancelled",
});

const UNAVAILABLE_STATUS = Object.freeze({
  available: false,
  engine: null,
  local: true,
  remote: false,
  requiresConsent: true,
  reason: "No speech input adapter is configured.",
  disclosure: "",
});

export class VoiceController {
  constructor({ getAdapter = () => null, onStateChange = () => {}, language = "en-US" } = {}) {
    this._getAdapter = getAdapter;
    this._onStateChange = onStateChange;
    this._language = language;
    this._state = VOICE_STATES.IDLE;
    this._transcript = "";
    this._interim = "";
    this._error = null;
    this._status = { ...UNAVAILABLE_STATUS };
    this._adapter = null;
    this._activeAdapter = null;
    this._session = 0;
    this._active = false;
  }

  get state() {
    return this._state;
  }

  get language() {
    return this._language;
  }

  setLanguage(language) {
    if (typeof language === "string" && language.trim()) this._language = language.trim();
  }

  availability() {
    const adapter = this._getAdapter();
    this._adapter = adapter;
    this._status = adapter && typeof adapter.status === "function" ? adapter.status() : { ...UNAVAILABLE_STATUS };
    return this._status;
  }

  snapshot() {
    return {
      state: this._state,
      transcript: this._transcript,
      interim: this._interim,
      error: this._error,
      status: { ...this._status },
    };
  }

  _emit() {
    try {
      this._onStateChange(this.snapshot());
    } catch {
      /* UI callback errors must not disrupt voice state */
    }
  }

  _transition(state, patch = {}) {
    this._state = state;
    if (Object.hasOwn(patch, "transcript")) this._transcript = patch.transcript;
    if (Object.hasOwn(patch, "interim")) this._interim = patch.interim;
    if (Object.hasOwn(patch, "error")) this._error = patch.error;
    this._emit();
  }

  startListening() {
    if (this._state === VOICE_STATES.LISTENING) {
      return this.stopListening();
    }
    if (this._state === VOICE_STATES.TRANSCRIBING) return false;
    const status = this.availability();
    if (!this._adapter || !status.available) {
      this._transition(VOICE_STATES.UNSUPPORTED, {
        transcript: "",
        interim: "",
        error: { kind: "unavailable", message: status.reason || "Speech recognition is unavailable." },
      });
      return false;
    }
    this._session += 1;
    const session = this._session;
    const adapter = this._adapter;
    this._activeAdapter = adapter;
    this._active = true;
    this._transition(VOICE_STATES.LISTENING, { transcript: "", interim: "", error: null });

    const isCurrent = () => session === this._session;
    const started = adapter.start({
      language: this._language,
      onInterim: (text) => {
        if (!isCurrent()) return;
        const value = String(text || "");
        this._interim = value;
        this._emit();
      },
      onFinal: (text) => {
        if (!isCurrent()) return;
        const value = String(text || "").trim();
        if (!value) return;
        this._transcript = value;
        this._interim = "";
        this._error = null;
        this._transition(VOICE_STATES.READY);
      },
      onError: (error) => {
        if (!isCurrent()) return;
        const mapped =
          error && typeof error === "object"
            ? { kind: error.kind || "error", message: error.message || "Speech recognition failed." }
            : { kind: "error", message: String(error || "Speech recognition failed.") };
        this._interim = "";
        if (mapped.kind === "permission") {
          this._transition(VOICE_STATES.PERMISSION_REQUIRED, { error: mapped });
        } else if (mapped.kind === "cancelled") {
          this._transition(VOICE_STATES.CANCELLED, { error: null });
        } else if (mapped.kind === "unavailable" && !status.available) {
          this._transition(VOICE_STATES.UNSUPPORTED, { error: mapped });
        } else {
          this._transition(VOICE_STATES.ERROR, { error: mapped });
        }
      },
      onEnd: () => {
        if (!isCurrent()) return;
        this._active = false;
        if (this._activeAdapter === adapter) this._activeAdapter = null;
        if (this._state === VOICE_STATES.LISTENING) {
          if (this._transcript.trim()) {
            this._transition(VOICE_STATES.READY, { interim: "" });
          } else {
            this._transition(VOICE_STATES.ERROR, {
              interim: "",
              error: {
                kind: "no-speech",
                message: "No speech was recognized. Try again and speak clearly.",
              },
            });
          }
        } else if (this._state === VOICE_STATES.TRANSCRIBING && !this._transcript.trim()) {
          this._transition(VOICE_STATES.ERROR, {
            interim: "",
            error: {
              kind: "no-speech",
              message: "No speech was recognized. Try again and speak clearly.",
            },
          });
        }
      },
    });
    if (started === false) {
      // The adapter reports failures through callbacks; if it returned false
      // without transitioning, make sure the UI does not stay stuck listening.
      if (isCurrent() && this._state === VOICE_STATES.LISTENING) {
        this._active = false;
        this._transition(VOICE_STATES.UNSUPPORTED, {
          interim: "",
          error: { kind: "unavailable", message: status.reason || "Speech recognition could not start." },
        });
      }
    }
    return true;
  }

  stopListening() {
    if (this._state !== VOICE_STATES.LISTENING) return false;
    const adapter = this._activeAdapter;
    this._transition(VOICE_STATES.TRANSCRIBING, { interim: "" });
    if (!adapter) {
      this._transition(VOICE_STATES.ERROR, {
        error: { kind: "error", message: "Speech recognition stopped unexpectedly." },
      });
      return false;
    }
    const stopped = adapter.stop();
    if (stopped === false) {
      // Stopped before the adapter was ready (for example while permission
      // prompt was still pending): abort and release the microphone.
      this._session += 1;
      this._active = false;
      this._activeAdapter = null;
      adapter.abort();
      this._transition(VOICE_STATES.CANCELLED, { interim: "", error: null });
      return false;
    }
    return true;
  }

  cancel() {
    if (this._state === VOICE_STATES.READY) {
      this.reset();
      return true;
    }
    if (![VOICE_STATES.LISTENING, VOICE_STATES.TRANSCRIBING].includes(this._state)) {
      if (this._state !== VOICE_STATES.IDLE) {
        this.reset();
        return true;
      }
      return false;
    }
    this._session += 1;
    const adapter = this._activeAdapter;
    this._active = false;
    this._activeAdapter = null;
    if (adapter) adapter.abort();
    this._transition(VOICE_STATES.CANCELLED, { interim: "", error: null });
    return true;
  }

  dismiss() {
    if (this._state === VOICE_STATES.IDLE) return false;
    if (this._state === VOICE_STATES.LISTENING || this._state === VOICE_STATES.TRANSCRIBING) {
      return this.cancel();
    }
    this.reset();
    return true;
  }

  reset() {
    if (this._state === VOICE_STATES.LISTENING || this._state === VOICE_STATES.TRANSCRIBING) {
      this._session += 1;
      const adapter = this._activeAdapter;
      this._activeAdapter = null;
      this._active = false;
      if (adapter) adapter.abort();
    }
    this._transition(VOICE_STATES.IDLE, { transcript: "", interim: "", error: null });
  }

  setTranscript(text) {
    if (this._state !== VOICE_STATES.READY) return;
    this._transcript = String(text ?? "");
    this._emit();
  }

  dispose() {
    this._session += 1;
    const adapter = this._activeAdapter;
    this._activeAdapter = null;
    this._active = false;
    if (adapter) adapter.abort();
    this._state = VOICE_STATES.IDLE;
    this._transcript = "";
    this._interim = "";
    this._error = null;
  }
}
