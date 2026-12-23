/* Local Markdown renderer: markdown-it + highlight.js + KaTeX, no raw HTML. */

const hasWindow = typeof window !== "undefined";
const markdownit = hasWindow ? window.markdownit : undefined;
const hljs = hasWindow ? window.hljs : undefined;
const katex = hasWindow ? window.katex : undefined;

function escapeHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function renderMath(tex, displayMode) {
  if (katex && typeof katex.renderToString === "function") {
    try {
      return katex.renderToString(tex, {
        displayMode,
        throwOnError: false,
        strict: "ignore",
        trust: false,
      });
    } catch {
      /* fall through to plain fallback */
    }
  }
  const tag = displayMode ? "div" : "span";
  const cls = displayMode ? "math-fallback math-block-fallback" : "math-fallback";
  return `<${tag} class="${cls}">${escapeHtml(tex)}</${tag}>`;
}

function isEscaped(src, index) {
  let backslashes = 0;
  for (let cursor = index - 1; cursor >= 0 && src[cursor] === "\\"; cursor -= 1) {
    backslashes += 1;
  }
  return backslashes % 2 === 1;
}

function mathInlineRule(state, silent) {
  const src = state.src;
  const pos = state.pos;
  const max = state.posMax;

  // \( ... \)
  if (src.startsWith("\\(", pos)) {
    const close = src.indexOf("\\)", pos + 2);
    if (close === -1 || close + 2 > max) return false;
    const content = src.slice(pos + 2, close);
    if (!content.trim()) return false;
    if (!silent) {
      const token = state.push("math_inline", "math", 0);
      token.content = content;
      token.markup = "\\(";
    }
    state.pos = close + 2;
    return true;
  }

  // $ ... $ (single dollar inline math; ignore $$ which is block math)
  if (src[pos] !== "$" || src[pos + 1] === "$") return false;
  if (isEscaped(src, pos)) return false;
  const start = pos + 1;
  if (start >= max) return false;
  if (/\s/.test(src[start])) return false;
  const newline = src.indexOf("\n", start);
  const limit = newline === -1 || newline > max ? max : newline;
  let cursor = start;
  let close = -1;
  while (cursor < limit) {
    const found = src.indexOf("$", cursor);
    if (found === -1 || found >= limit) break;
    if (!isEscaped(src, found) && found > start && !/\s/.test(src[found - 1])) {
      close = found;
      break;
    }
    cursor = found + 1;
  }
  if (close === -1) return false;
  const content = src.slice(start, close);
  if (!content.trim()) return false;
  if (!silent) {
    const token = state.push("math_inline", "math", 0);
    token.content = content;
    token.markup = "$";
  }
  state.pos = close + 1;
  return true;
}

function mathBlockRule(state, startLine, endLine, silent) {
  let pos = state.bMarks[startLine] + state.tShift[startLine];
  let max = state.eMarks[startLine];
  if (state.sCount[startLine] - state.blkIndent >= 4) return false;
  const firstLine = state.src.slice(pos, max).trim();
  if (!firstLine.startsWith("$$") && !firstLine.startsWith("\\[")) return false;
  if (silent) return true;

  const openToken = firstLine.startsWith("$$") ? "$$" : "\\[";
  const closeToken = openToken === "$$" ? "$$" : "\\]";
  let content = "";

  if (firstLine.startsWith(openToken) && firstLine.endsWith(closeToken) && firstLine.length >= openToken.length + closeToken.length + 2) {
    content = firstLine.slice(openToken.length, -closeToken.length).trim();
    state.line = startLine + 1;
  } else {
    const lines = [];
    const firstRest = firstLine.slice(openToken.length);
    if (firstRest.trim()) lines.push(firstRest.trim());
    let nextLine = startLine + 1;
    let foundClose = false;
    while (nextLine < endLine) {
      pos = state.bMarks[nextLine] + state.tShift[nextLine];
      max = state.eMarks[nextLine];
      const line = state.src.slice(pos, max).trim();
      if (!line) {
        lines.push("");
        nextLine += 1;
        continue;
      }
      if (line.endsWith(closeToken)) {
        const before = line.slice(0, -closeToken.length).trim();
        if (before) lines.push(before);
        foundClose = true;
        nextLine += 1;
        break;
      }
      lines.push(line);
      nextLine += 1;
    }
    if (!foundClose) return false;
    content = lines.join("\n").trim();
    state.line = nextLine;
  }
  if (!content) return false;

  const token = state.push("math_block", "math", 0);
  token.block = true;
  token.content = content;
  token.markup = openToken;
  token.map = [startLine, state.line];
  return true;
}

function mathPlugin(md) {
  md.inline.ruler.before("escape", "math_inline", mathInlineRule);
  md.block.ruler.before("fence", "math_block", mathBlockRule, {
    alt: ["paragraph", "reference", "blockquote", "list"],
  });
  md.renderer.rules.math_inline = (tokens, idx) =>
    renderMath(tokens[idx].content, false);
  md.renderer.rules.math_block = (tokens, idx) =>
    `<div class="math-block">${renderMath(tokens[idx].content, true)}</div>\n`;
}

function codeBlockShell(language, codeHtml) {
  const label = escapeHtml(language || "code");
  return (
    '<div class="code-block-wrap">' +
    '<div class="code-block-bar">' +
    `<span class="code-lang">${label}</span>` +
    '<button type="button" class="code-copy-btn" data-action="copy-code">Copy</button>' +
    "</div>" +
    `<pre class="code-block hljs"><code${codeHtml}</code></pre>` +
    "</div>"
  );
}

function highlightCode(code, languageName) {
  const language = String(languageName || "")
    .trim()
    .split(/\s+/)[0]
    .toLowerCase();
  const safeLanguage = /^[a-z0-9_+#.-]+$/.test(language) ? language : "";
  if (safeLanguage && hljs && typeof hljs.getLanguage === "function") {
    if (hljs.getLanguage(safeLanguage)) {
      try {
        const result = hljs.highlight(code, {
          language: safeLanguage,
          ignoreIllegals: true,
        });
        return codeBlockShell(safeLanguage, ` class="language-${safeLanguage}">${result.value}`);
      } catch {
        /* fall back to plain code */
      }
    }
  }
  const cls = safeLanguage ? ` class="language-${safeLanguage}"` : "";
  return codeBlockShell(safeLanguage, `${cls}>${escapeHtml(code)}`);
}

let renderer = null;

function getRenderer() {
  if (renderer) return renderer;
  if (!markdownit) {
    renderer = {
      render: (text) => `<pre class="code-block">${escapeHtml(text)}</pre>`,
    };
    return renderer;
  }
  const md = markdownit({
    html: false,
    linkify: false,
    typographer: false,
    breaks: true,
    highlight: highlightCode,
  });
  md.use(mathPlugin);
  const baseValidateLink = md.validateLink.bind(md);
  md.validateLink = (url) => {
    const trimmed = String(url || "").trim();
    if (!/^https?:\/\//i.test(trimmed)) return false;
    return baseValidateLink(trimmed);
  };
  const defaultLinkOpen =
    md.renderer.rules.link_open ||
    ((tokens, idx, options, env, self) => self.renderToken(tokens, idx, options));
  md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
    const token = tokens[idx];
    token.attrSet("data-external-link", "true");
    token.attrSet("rel", "noopener noreferrer");
    return defaultLinkOpen(tokens, idx, options, env, self);
  };
  md.renderer.rules.image = (tokens, idx) => {
    const alt = tokens[idx].content || tokens[idx].attrGet("alt") || "image";
    return `<span class="image-placeholder">[image: ${escapeHtml(alt)}]</span>`;
  };
  renderer = md;
  return renderer;
}

export function renderMarkdown(text) {
  const source = String(text ?? "");
  try {
    return getRenderer().render(source);
  } catch {
    return `<pre class="code-block">${escapeHtml(source)}</pre>`;
  }
}

export { escapeHtml };
