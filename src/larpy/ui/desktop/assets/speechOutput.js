// Speech output: Markdown-to-speech preparation, sentence-aware chunking, and
// a controllable wrapper around the native Web Speech synthesis API.

export const MAX_SPEECH_CHARS = 6000;
export const SPEECH_TRUNCATION_NOTE = "The rest of this reply is in the chat.";

const GREEK_LETTERS = {
  alpha: "alpha",
  beta: "beta",
  gamma: "gamma",
  delta: "delta",
  epsilon: "epsilon",
  zeta: "zeta",
  eta: "eta",
  theta: "theta",
  iota: "iota",
  kappa: "kappa",
  lambda: "lambda",
  mu: "mu",
  nu: "nu",
  xi: "xi",
  pi: "pi",
  rho: "rho",
  sigma: "sigma",
  tau: "tau",
  upsilon: "upsilon",
  phi: "phi",
  chi: "chi",
  psi: "psi",
  omega: "omega",
  Gamma: "gamma",
  Delta: "delta",
  Theta: "theta",
  Lambda: "lambda",
  Pi: "pi",
  Sigma: "sigma",
  Phi: "phi",
  Psi: "psi",
  Omega: "omega",
};

const LATEX_WORDS = {
  times: " times ",
  cdot: " times ",
  div: " divided by ",
  pm: " plus or minus ",
  mp: " minus or plus ",
  leq: " less than or equal to ",
  le: " less than or equal to ",
  geq: " greater than or equal to ",
  ge: " greater than or equal to ",
  neq: " not equal to ",
  ne: " not equal to ",
  approx: " approximately ",
  equiv: " equivalent to ",
  infty: " infinity ",
  sum: " sum ",
  prod: " product ",
  int: " integral ",
  lim: " limit ",
  partial: " partial ",
  nabla: " del ",
  degree: " degrees ",
  circ: " degrees ",
  in: " in ",
  subset: " subset of ",
  cup: " union ",
  cap: " intersection ",
  forall: " for all ",
  exists: " there exists ",
  to: " to ",
  rightarrow: " to ",
  leftarrow: " from ",
  Rightarrow: " implies ",
  Leftarrow: " is implied by ",
  leftrightarrow: " if and only if ",
  log: " log ",
  ln: " natural log ",
  sin: " sin ",
  cos: " cos ",
  tan: " tan ",
  cot: " cot ",
  sec: " sec ",
  csc: " csc ",
  hbar: " h bar ",
  ldots: " and so on ",
  dots: " and so on ",
  cdots: " and so on ",
  left: "",
  right: "",
  quad: " ",
  qquad: " ",
  displaystyle: "",
  textstyle: "",
  mathrm: "",
  mathbf: "",
  mathit: "",
  operatorname: "",
};

function decodeEntities(value) {
  return value
    .replaceAll("&nbsp;", " ")
    .replaceAll("&amp;", "&")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&apos;", "'");
}

export function latexToSpeech(tex) {
  let text = String(tex ?? "");
  // \text{...}, \mathrm{...}, \operatorname{...}: keep contents.
  for (let pass = 0; pass < 3; pass += 1) {
    text = text.replace(/\\(?:text|textrm|textbf|mathrm|mathbf|mathit|operatorname)\s*\{([^{}]*)\}/g, " $1 ");
    text = text.replace(/\\frac\s*\{([^{}]*)\}\s*\{([^{}]*)\}/g, " $1 over $2 ");
    text = text.replace(/\\dfrac\s*\{([^{}]*)\}\s*\{([^{}]*)\}/g, " $1 over $2 ");
    text = text.replace(/\\tfrac\s*\{([^{}]*)\}\s*\{([^{}]*)\}/g, " $1 over $2 ");
    text = text.replace(/\\sqrt\s*\[([^\]]*)\]\s*\{([^{}]*)\}/g, " $1 root of $2 ");
    text = text.replace(/\\sqrt\s*\{([^{}]*)\}/g, " square root of $1 ");
  }
  text = text.replace(/\\([A-Za-z]+)/g, (_match, name) => {
    if (Object.hasOwn(GREEK_LETTERS, name)) return ` ${GREEK_LETTERS[name]} `;
    if (Object.hasOwn(LATEX_WORDS, name)) return LATEX_WORDS[name];
    return ` ${name} `;
  });
  text = text
    .replace(/\\%|%/g, " percent ")
    .replace(/\\times/g, " times ")
    .replace(/\\pm/g, " plus or minus ")
    .replace(/\^\{([^{}]+)\}/g, " to the power $1 ")
    .replace(/\^2(?![0-9])/g, " squared")
    .replace(/\^3(?![0-9])/g, " cubed")
    .replace(/\^([A-Za-z0-9+-])/g, " to the power $1 ")
    .replace(/_\{([^{}]+)\}/g, " sub $1 ")
    .replace(/_([A-Za-z0-9]+)/g, " sub $1 ")
    .replace(/\\[,;:!]/g, " ")
    .replace(/\\\{/g, "{")
    .replace(/\\\}/g, "}")
    .replace(/\\\\/g, " ")
    .replace(/\\/g, " ")
    .replace(/[${}]/g, " ");
  return text;
}

function stripMarkdown(markdown) {
  let text = String(markdown ?? "").replace(/\r\n?/g, "\n");
  // Fenced code blocks are not read aloud token-by-token.
  text = text.replace(/```[\s\S]*?```/g, " Code block omitted. ");
  text = text.replace(/~~~[\s\S]*?~~~/g, " Code block omitted. ");
  // Display and inline math become readable approximate prose.
  text = text.replace(/\$\$([\s\S]*?)\$\$/g, (_m, body) => ` ${latexToSpeech(body)} `);
  text = text.replace(/\\\[([\s\S]*?)\\\]/g, (_m, body) => ` ${latexToSpeech(body)} `);
  text = text.replace(/\\\(([\s\S]*?)\\\)/g, (_m, body) => ` ${latexToSpeech(body)} `);
  text = text.replace(/\$([^$\n]+?)\$/g, (_m, body) => ` ${latexToSpeech(body)} `);
  text = text.replace(/`([^`]+)`/g, "$1");
  // Links and images.
  text = text.replace(/!\[([^\]]*)\]\([^)]*\)/g, (_m, alt) => ` image: ${alt || "illustration"} `);
  text = text.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  // Structural Markdown.
  text = text.replace(/^[ \t]{0,3}#{1,6}[ \t]*/gm, "");
  text = text.replace(/^[ \t]*>[ \t]?/gm, "");
  text = text.replace(/^[ \t]*[-*+][ \t]+/gm, "");
  text = text.replace(/^[ \t]*([-*_][ \t]*){3,}$/gm, " ");
  text = text.replace(/<\/?[A-Za-z][^>]*>/g, " ");
  text = text.replace(/(\*\*|__)(.+?)\1/g, "$2");
  text = text.replace(/~~(.+?)~~/g, "$1");
  text = text.replace(/(^|[^\w*])\*([^*\n]+?)\*(?=[^\w*]|$)/g, "$1$2");
  text = text.replace(/(^|[^\w_])_([^_\n]+?)_(?=[^\w_]|$)/g, "$1$2");
  text = text.replace(/\|/g, " ");
  text = text.replace(/\\([\\`*_{}[\]()#+\-.!])/g, "$1");
  text = decodeEntities(text);
  return text.replace(/[ \t]+/g, " ").replace(/\s*\n\s*/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
}

export function prepareSpeechText(markdown) {
  let text = stripMarkdown(markdown).replace(/\s+/g, " ").trim();
  if (text.length > MAX_SPEECH_CHARS) {
    const cut = text.slice(0, MAX_SPEECH_CHARS);
    const boundary = Math.max(cut.lastIndexOf(". "), cut.lastIndexOf("! "), cut.lastIndexOf("? "));
    const head = boundary > MAX_SPEECH_CHARS * 0.6 ? cut.slice(0, boundary + 1) : cut.slice(0, MAX_SPEECH_CHARS).trimEnd();
    text = `${head} … ${SPEECH_TRUNCATION_NOTE}`;
  }
  return text;
}

function splitLongPiece(piece, maxChars) {
  const parts = [];
  let remaining = piece.trim();
  while (remaining.length > maxChars) {
    let cut = remaining.lastIndexOf(", ", maxChars);
    if (cut < maxChars * 0.45) cut = remaining.lastIndexOf("; ", maxChars);
    if (cut < maxChars * 0.45) cut = remaining.lastIndexOf(" ", maxChars);
    if (cut <= 0) cut = maxChars;
    const head = remaining.slice(0, cut + (remaining[cut] === "," || remaining[cut] === ";" ? 1 : 0)).trim();
    if (!head) break;
    parts.push(head);
    remaining = remaining.slice(cut + 1).trim();
  }
  if (remaining) parts.push(remaining);
  return parts;
}

export function splitSpeechChunks(text, maxChars = 220) {
  const clean = String(text ?? "").trim();
  if (!clean) return [];
  const limit = Math.max(60, Number(maxChars) || 220);
  if (clean.length <= limit) return [clean];
  const sentences = clean.match(/[^.!?。！？;]+[.!?。！？;]*\s*/g) || [clean];
  const chunks = [];
  let current = "";
  const pushCurrent = () => {
    if (current.trim()) chunks.push(current.trim());
    current = "";
  };
  for (const rawSentence of sentences) {
    const sentence = rawSentence.trim();
    if (!sentence) continue;
    if (sentence.length > limit) {
      pushCurrent();
      for (const piece of splitLongPiece(sentence, limit)) chunks.push(piece);
      continue;
    }
    const candidate = current ? `${current} ${sentence}` : sentence;
    if (candidate.length <= limit) {
      current = candidate;
    } else {
      pushCurrent();
      current = sentence;
    }
  }
  pushCurrent();
  return chunks;
}

export class SpeechOutputController {
  constructor({ scope = globalThis, onStateChange = () => {}, chunkLength = 220 } = {}) {
    this._scope = scope;
    this._onStateChange = onStateChange;
    this._chunkLength = chunkLength;
    this._synth = scope && scope.speechSynthesis ? scope.speechSynthesis : null;
    this._Utterance = scope && scope.SpeechSynthesisUtterance ? scope.SpeechSynthesisUtterance : null;
    this._state = "idle";
    this._session = 0;
    this._chunks = [];
    this._index = 0;
    this._options = {};
    this._lastText = null;
    this._lastOptions = null;
    this._lastError = null;
  }

  get state() {
    return this._state;
  }

  get lastError() {
    return this._lastError;
  }

  availability() {
    if (!this._synth || typeof this._synth.speak !== "function" || !this._Utterance) {
      return {
        available: false,
        engine: "System speech synthesis (Web Speech API)",
        local: true,
        reason: "Speech synthesis is not available in this window engine.",
      };
    }
    return {
      available: true,
      engine: "System speech synthesis (Web Speech API)",
      local: true,
      reason: null,
    };
  }

  getVoices() {
    if (!this._synth || typeof this._synth.getVoices !== "function") return [];
    try {
      const voices = this._synth.getVoices() || [];
      return Array.from(voices).map((voice) => ({
        name: String(voice.name || ""),
        lang: String(voice.lang || ""),
        default: Boolean(voice.default),
        localService: Boolean(voice.localService),
      }));
    } catch {
      return [];
    }
  }

  onVoicesChanged(callback) {
    if (!this._synth || typeof this._synth.addEventListener !== "function") return () => {};
    const handler = () => callback(this.getVoices());
    try {
      this._synth.addEventListener("voiceschanged", handler);
    } catch {
      return () => {};
    }
    return () => {
      try {
        this._synth.removeEventListener("voiceschanged", handler);
      } catch {
        /* ignore */
      }
    };
  }

  _emit(extra = {}) {
    const payload = {
      state: this._state,
      chunkIndex: this._index,
      chunkCount: this._chunks.length,
      ...extra,
    };
    try {
      this._onStateChange(payload);
    } catch {
      /* UI callback errors must not break speech */
    }
  }

  _setState(state, extra = {}) {
    this._state = state;
    this._emit(extra);
  }

  _finish(session) {
    if (session !== this._session) return;
    this._chunks = [];
    this._index = 0;
    this._setState("idle");
  }

  _speakNext(session) {
    if (session !== this._session) return;
    if (this._index >= this._chunks.length) {
      this._finish(session);
      return;
    }
    const chunk = this._chunks[this._index];
    let utterance;
    try {
      utterance = new this._Utterance(chunk);
    } catch (error) {
      this._lastError = "Speech synthesis could not create an utterance.";
      this._setState("idle", { error: this._lastError });
      return;
    }
    const rate = Number(this._options.rate);
    utterance.rate = Number.isFinite(rate) ? Math.min(2, Math.max(0.5, rate)) : 1;
    const rawVoices = [];
    try {
      rawVoices.push(...Array.from(this._synth.getVoices() || []));
    } catch {
      /* ignore voice list errors */
    }
    const selected =
      (this._options.voiceName && rawVoices.find((voice) => voice.name === this._options.voiceName)) ||
      (this._options.lang && rawVoices.find((voice) => String(voice.lang || "").toLowerCase() === String(this._options.lang).toLowerCase())) ||
      null;
    if (selected) {
      utterance.voice = selected;
      if (selected.lang) utterance.lang = selected.lang;
    } else if (this._options.lang) {
      utterance.lang = this._options.lang;
    }
    utterance.onend = () => {
      if (session !== this._session) return;
      this._index += 1;
      this._speakNext(session);
    };
    utterance.onerror = (event) => {
      if (session !== this._session) return;
      const code = event && event.error ? String(event.error) : "synthesis-failed";
      if (code === "interrupted" || code === "canceled") {
        this._finish(session);
        return;
      }
      this._lastError = `Speech synthesis failed (${code}).`;
      this._setState("idle", { error: this._lastError });
    };
    try {
      if (typeof this._synth.paused === "boolean" && this._synth.paused && typeof this._synth.resume === "function") {
        this._synth.resume();
      }
      this._synth.speak(utterance);
    } catch (error) {
      this._lastError = "Speech synthesis failed to start.";
      this._setState("idle", { error: this._lastError });
    }
  }

  speak(text, options = {}) {
    if (options.muted) {
      return { spoken: false, reason: "muted", chunks: 0 };
    }
    const availability = this.availability();
    if (!availability.available) {
      this._lastError = availability.reason;
      return { spoken: false, reason: "unavailable", chunks: 0 };
    }
    const prepared = prepareSpeechText(text);
    const chunks = splitSpeechChunks(prepared, options.chunkLength || this._chunkLength);
    if (!chunks.length) {
      return { spoken: false, reason: "empty", chunks: 0 };
    }
    this._session += 1;
    const session = this._session;
    try {
      this._synth.cancel();
    } catch {
      /* ignore */
    }
    this._lastText = String(text ?? "");
    this._lastOptions = { ...options };
    this._options = { ...options };
    this._chunks = chunks;
    this._index = 0;
    this._lastError = null;
    this._setState("speaking");
    this._speakNext(session);
    return { spoken: true, chunks: chunks.length };
  }

  pause() {
    if (this._state !== "speaking" || !this._synth) return false;
    try {
      if (typeof this._synth.pause === "function") {
        this._synth.pause();
        this._setState("paused");
        return true;
      }
    } catch {
      /* ignore */
    }
    return false;
  }

  resume() {
    if (this._state !== "paused" || !this._synth) return false;
    try {
      if (typeof this._synth.resume === "function") {
        this._synth.resume();
        this._setState("speaking");
        return true;
      }
    } catch {
      /* ignore */
    }
    return false;
  }

  stop() {
    this._session += 1;
    const wasActive = this._state !== "idle";
    this._chunks = [];
    this._index = 0;
    this._lastError = null;
    try {
      if (this._synth && typeof this._synth.cancel === "function") this._synth.cancel();
    } catch {
      /* ignore */
    }
    if (wasActive) this._setState("idle");
    return true;
  }

  replay() {
    if (this._lastText == null || !this._lastOptions) {
      return { spoken: false, reason: "nothing", chunks: 0 };
    }
    return this.speak(this._lastText, this._lastOptions);
  }

  dispose() {
    this.stop();
  }
}
