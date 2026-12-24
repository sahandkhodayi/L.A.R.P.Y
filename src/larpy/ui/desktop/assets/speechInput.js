// Speech input adapters. Microphone access is always explicitly started and
// stopped by the user; these adapters release resources on end/abort/cleanup.

const ERROR_COPY = {
  "not-allowed": {
    kind: "permission",
    message:
      "Microphone permission was denied. Allow microphone access in the window or system privacy settings, then try again.",
  },
  "service-not-allowed": {
    kind: "permission",
    message:
      "Speech recognition was not permitted. Allow microphone access in the window and try again.",
  },
  "audio-capture": {
    kind: "unavailable",
    message: "No microphone was found, or it could not be opened.",
  },
  "no-speech": {
    kind: "no-speech",
    message: "No speech was detected. Try again and speak clearly.",
  },
  network: {
    kind: "network",
    message:
      "Speech recognition failed because the speech service is unreachable. Browser recognition may use an online speech service.",
  },
  "language-not-supported": {
    kind: "language",
    message: "The speech engine does not support the selected language. Try another language.",
  },
  aborted: {
    kind: "cancelled",
    message: "Speech recognition was cancelled.",
  },
};

export function mapSpeechError(code) {
  const key = String(code || "").trim();
  if (Object.hasOwn(ERROR_COPY, key)) return { code: key, ...ERROR_COPY[key] };
  return {
    code: key || "unknown",
    kind: "error",
    message: `Speech recognition failed${key ? ` (${key})` : ""}.`,
  };
}

export function mapMediaError(error) {
  const name = String(error && error.name ? error.name : "").trim();
  if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
    return {
      code: name || "NotAllowedError",
      kind: "permission",
      message:
        "Microphone permission was denied. Allow microphone access in the window or system privacy settings, then try again.",
    };
  }
  if (name === "NotFoundError" || name === "DevicesNotFoundError") {
    return {
      code: name,
      kind: "unavailable",
      message: "No microphone was found on this device.",
    };
  }
  if (name === "NotReadableError" || name === "TrackStartError") {
    return {
      code: name,
      kind: "unavailable",
      message: "The microphone is already in use or cannot be opened.",
    };
  }
  if (name === "AbortError") {
    return { code: name, kind: "cancelled", message: "Microphone recording was cancelled." };
  }
  return {
    code: name || "unknown",
    kind: "error",
    message: `Microphone access failed${name ? ` (${name})` : ""}.`,
  };
}

const BROWSER_DISCLOSURE =
  "Browser speech recognition may send microphone audio to your browser or webview vendor's online speech service. L.A.R.P.Y. does not store your audio. You can switch to local Whisper in Settings if it is installed.";
const LOCAL_DISCLOSURE =
  "Microphone audio is recorded only while you are speaking and is transcribed on this device's CPU by faster-whisper. Audio is not uploaded and is discarded after transcription.";

export class WebSpeechInputAdapter {
  constructor({ scope = globalThis, RecognitionClass = null } = {}) {
    this._scope = scope;
    this._RecognitionClass =
      RecognitionClass || scope.SpeechRecognition || scope.webkitSpeechRecognition || null;
    this._recognition = null;
    this._active = false;
    this._session = 0;
    this.kind = "browser";
  }

  status() {
    if (!this._RecognitionClass) {
      return {
        available: false,
        engine: "Browser speech recognition (Web Speech API)",
        local: false,
        remote: true,
        requiresConsent: true,
        disclosure: BROWSER_DISCLOSURE,
        reason:
          "This window's web engine does not provide speech recognition (Web Speech API). Install the optional local Whisper voice extra or use a browser with speech recognition.",
      };
    }
    return {
      available: true,
      engine: "Browser speech recognition (Web Speech API)",
      local: false,
      remote: true,
      requiresConsent: true,
      disclosure: BROWSER_DISCLOSURE,
      reason: null,
    };
  }

  start({ language = "en-US", onInterim = () => {}, onFinal = () => {}, onError = () => {}, onEnd = () => {} } = {}) {
    if (!this._RecognitionClass) {
      onError({ kind: "unavailable", message: this.status().reason });
      onEnd();
      return false;
    }
    if (this._active) this.abort();
    this._session += 1;
    const session = this._session;
    let settled = false;
    let recognition;
    try {
      recognition = new this._RecognitionClass();
    } catch (error) {
      onError({ kind: "error", message: "Speech recognition could not be initialized." });
      onEnd();
      return false;
    }
    try {
      recognition.lang = language || "en-US";
      recognition.continuous = false;
      recognition.interimResults = true;
      recognition.maxAlternatives = 1;
    } catch {
      /* some engines are picky about optional properties */
    }
    const isCurrent = () => session === this._session;

    const cleanup = () => {
      for (const handler of ["onstart", "onresult", "onerror", "onend", "onaudiostart", "onaudioend"]) {
        try {
          recognition[handler] = null;
        } catch {
          /* ignore */
        }
      }
      if (this._recognition === recognition) this._recognition = null;
      this._active = false;
    };

    const finish = () => {
      if (settled || !isCurrent()) return;
      settled = true;
      cleanup();
      onEnd();
    };

    recognition.onresult = (event) => {
      if (!isCurrent()) return;
      const results = (event && event.results) || [];
      let finalText = "";
      let interimText = "";
      for (let index = 0; index < results.length; index += 1) {
        const result = results[index];
        const alternative = result && result[0];
        const text = alternative && alternative.transcript ? String(alternative.transcript).trim() : "";
        if (!text) continue;
        if (result.isFinal) {
          finalText = finalText ? `${finalText} ${text}` : text;
        } else {
          interimText = interimText ? `${interimText} ${text}` : text;
        }
      }
      const combined = [finalText, interimText].filter(Boolean).join(" ").trim();
      if (combined) onInterim(combined);
      if (finalText) onFinal(finalText);
    };
    recognition.onerror = (event) => {
      if (!isCurrent()) return;
      const mapped = mapSpeechError(event && event.error);
      if (!settled) {
        settled = true;
        cleanup();
        onError(mapped);
        onEnd();
      }
    };
    recognition.onend = () => {
      finish();
    };

    this._recognition = recognition;
    this._active = true;
    try {
      recognition.start();
    } catch (error) {
      this._active = false;
      this._recognition = null;
      cleanup();
      if (isCurrent()) {
        onError({ kind: "error", message: "Could not start speech recognition." });
        onEnd();
      }
      return false;
    }
    return true;
  }

  stop() {
    const recognition = this._recognition;
    if (!recognition) return false;
    try {
      recognition.stop();
    } catch {
      /* ignore */
    }
    return true;
  }

  abort() {
    this._session += 1;
    const recognition = this._recognition;
    this._recognition = null;
    this._active = false;
    if (recognition) {
      for (const handler of ["onstart", "onresult", "onerror", "onend", "onaudiostart", "onaudioend"]) {
        try {
          recognition[handler] = null;
        } catch {
          /* ignore */
        }
      }
      try {
        recognition.abort();
      } catch {
        try {
          recognition.stop();
        } catch {
          /* ignore */
        }
      }
    }
    return true;
  }
}

function readBlobAsDataUrl(blob, scope) {
  return new Promise((resolve, reject) => {
    const FileReaderCtor = scope.FileReader || globalThis.FileReader;
    if (!FileReaderCtor) {
      reject(new Error("FileReader is unavailable."));
      return;
    }
    const reader = new FileReaderCtor();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(reader.error || new Error("Could not read recording."));
    reader.readAsDataURL(blob);
  });
}

export class LocalWhisperInputAdapter {
  constructor({
    scope = globalThis,
    transcribe,
    backendStatus = null,
    RecorderClass = null,
    mediaDevices = null,
    BlobClass = null,
    blobToDataUrl = null,
    maxDurationMs = 60000,
  } = {}) {
    this._scope = scope;
    this._transcribe = typeof transcribe === "function" ? transcribe : null;
    this._backendStatus = backendStatus || { available: false, reason: "Local speech recognition is not available." };
    this._RecorderClass = RecorderClass || scope.MediaRecorder || null;
    this._mediaDevices = mediaDevices || (scope.navigator && scope.navigator.mediaDevices) || null;
    this._BlobClass = BlobClass || scope.Blob || globalThis.Blob || null;
    this._blobToDataUrl = blobToDataUrl;
    this._maxDurationMs = maxDurationMs;
    this._session = 0;
    this._stream = null;
    this._recorder = null;
    this._chunks = [];
    this._timer = null;
    this._aborted = false;
    this.kind = "local";
  }

  status() {
    const base = {
      engine: "Local Whisper (faster-whisper CPU)",
      local: true,
      remote: false,
      requiresConsent: true,
      disclosure: LOCAL_DISCLOSURE,
      model: this._backendStatus.model || null,
      installHint: this._backendStatus.install_hint || 'pip install -e ".[voice]"',
    };
    if (!this._backendStatus.available || !this._transcribe) {
      return {
        ...base,
        available: false,
        reason: this._backendStatus.reason || "Local speech recognition is not installed.",
      };
    }
    if (
      !this._RecorderClass ||
      !this._mediaDevices ||
      typeof this._mediaDevices.getUserMedia !== "function"
    ) {
      return {
        ...base,
        available: false,
        reason: "Microphone recording is not available in this window engine.",
      };
    }
    return { ...base, available: true, reason: null };
  }

  _cleanupRecorder() {
    if (this._timer) {
      clearTimeout(this._timer);
      this._timer = null;
    }
    const stream = this._stream;
    this._stream = null;
    if (stream && typeof stream.getTracks === "function") {
      for (const track of stream.getTracks()) {
        try {
          track.stop();
        } catch {
          /* ignore */
        }
      }
    }
    const recorder = this._recorder;
    this._recorder = null;
    if (recorder) {
      for (const handler of ["ondataavailable", "onerror", "onstop", "onstart"]) {
        try {
          recorder[handler] = null;
        } catch {
          /* ignore */
        }
      }
    }
  }

  _stopRecorderIfNeeded() {
    const recorder = this._recorder;
    if (!recorder) return;
    try {
      if (recorder.state !== "inactive") recorder.stop();
    } catch {
      /* ignore */
    }
  }

  async start({ language = "en-US", onInterim = () => {}, onFinal = () => {}, onError = () => {}, onEnd = () => {} } = {}) {
    const status = this.status();
    if (!status.available) {
      onError({ kind: "unavailable", message: status.reason });
      onEnd();
      return false;
    }
    this.abort();
    this._session += 1;
    const session = this._session;
    this._aborted = false;
    this._chunks = [];
    onInterim("Recording… tap stop when you finish speaking.");

    let stream;
    try {
      stream = await this._mediaDevices.getUserMedia({ audio: true });
    } catch (error) {
      if (session !== this._session) return false;
      onError(mapMediaError(error));
      onEnd();
      return false;
    }
    if (session !== this._session || this._aborted) {
      if (stream && typeof stream.getTracks === "function") {
        for (const track of stream.getTracks()) {
          try {
            track.stop();
          } catch {
            /* ignore */
          }
        }
      }
      return false;
    }
    this._stream = stream;
    let recorder;
    try {
      recorder = new this._RecorderClass(stream);
    } catch (error) {
      this._cleanupRecorder();
      onError(mapMediaError(error));
      onEnd();
      return false;
    }
    this._recorder = recorder;
    const isCurrent = () => session === this._session;

    recorder.ondataavailable = (event) => {
      if (isCurrent() && event && event.data && Number(event.data.size) > 0) {
        this._chunks.push(event.data);
      }
    };
    recorder.onerror = (event) => {
      if (!isCurrent()) return;
      const err = (event && event.error) || event;
      this._cleanupRecorder();
      onError(mapMediaError(err));
      onEnd();
    };
    recorder.onstop = () => {
      void this._finalize(session, language, onFinal, onError, onEnd);
    };
    try {
      recorder.start();
    } catch (error) {
      this._cleanupRecorder();
      onError({ kind: "error", message: "Microphone recording could not start." });
      onEnd();
      return false;
    }
    if (this._maxDurationMs > 0) {
      this._timer = setTimeout(() => {
        if (isCurrent()) this.stop();
      }, this._maxDurationMs);
    }
    return true;
  }

  async _finalize(session, language, onFinal, onError, onEnd) {
    if (session !== this._session) return;
    const chunks = this._chunks;
    this._chunks = [];
    const recorder = this._recorder;
    const mimeType = (recorder && recorder.mimeType) || (chunks[0] && chunks[0].type) || "audio/webm";
    this._cleanupRecorder();
    if (this._aborted) {
      onEnd();
      return;
    }
    try {
      if (!chunks.length) {
        onError({ kind: "no-speech", message: "No audio was captured. Try again." });
        onEnd();
        return;
      }
      const blob =
        typeof this._BlobClass === "function" ? new this._BlobClass(chunks, { type: mimeType }) : chunks[0];
      const toDataUrl = this._blobToDataUrl || ((value) => readBlobAsDataUrl(value, this._scope));
      const dataUrl = await toDataUrl(blob);
      if (session !== this._session || this._aborted) return;
      const result = await this._transcribe(dataUrl, mimeType, language);
      if (session !== this._session || this._aborted) return;
      const text = result && typeof result.text === "string" ? result.text.trim() : "";
      if (!text) {
        onError({
          kind: "no-speech",
          message: "No speech was recognized in the recording. Try again, a little louder.",
        });
      } else {
        onFinal(text);
      }
    } catch (error) {
      if (session !== this._session) return;
      const message =
        error && typeof error === "object" && error.message
          ? String(error.message)
          : "Local transcription failed.";
      onError({ kind: "error", message });
    }
    if (session === this._session) onEnd();
  }

  stop() {
    if (!this._recorder) return false;
    this._stopRecorderIfNeeded();
    return true;
  }

  abort() {
    this._session += 1;
    this._aborted = true;
    this._chunks = [];
    this._stopRecorderIfNeeded();
    this._cleanupRecorder();
    this._recorder = null;
    return true;
  }
}
