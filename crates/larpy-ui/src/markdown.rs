//! Lightweight Markdown parsing for native Iced rendering (no WebView/JS).

use larpy_reader::math::latex_to_unicode;

#[derive(Debug, Clone, PartialEq)]
pub struct MdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub math: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MdBlock {
    Paragraph(Vec<MdSpan>),
    Heading { level: u8, spans: Vec<MdSpan> },
    CodeBlock { language: String, code: String },
    ListItem { marker: String, spans: Vec<MdSpan> },
    Quote(Vec<MdSpan>),
    Rule,
}

#[derive(Debug, Clone, Copy, Default)]
struct InlineStyle {
    bold: bool,
    italic: bool,
}

pub fn parse_markdown(input: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut paragraph_lines: Vec<String> = Vec::new();
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            index += 1;
            continue;
        }
        if let Some(language) = fence_language(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            let mut code_lines = Vec::new();
            index += 1;
            while index < lines.len() {
                let candidate = lines[index].trim_start();
                if candidate.starts_with("```") || candidate.starts_with("~~~") {
                    index += 1;
                    break;
                }
                code_lines.push(lines[index]);
                index += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                language,
                code: code_lines.join("\n"),
            });
            continue;
        }
        if is_rule(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            blocks.push(MdBlock::Rule);
            index += 1;
            continue;
        }
        if let Some((level, heading)) = heading(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            blocks.push(MdBlock::Heading {
                level,
                spans: parse_inline(heading, InlineStyle::default()),
            });
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            let content = rest.strip_prefix(' ').unwrap_or(rest);
            blocks.push(MdBlock::Quote(parse_inline(
                content,
                InlineStyle::default(),
            )));
            index += 1;
            continue;
        }
        if let Some((marker, rest)) = list_item(trimmed) {
            flush_paragraph(&mut blocks, &mut paragraph_lines);
            blocks.push(MdBlock::ListItem {
                marker,
                spans: parse_inline(rest, InlineStyle::default()),
            });
            index += 1;
            continue;
        }
        paragraph_lines.push(trimmed.to_string());
        index += 1;
    }
    flush_paragraph(&mut blocks, &mut paragraph_lines);
    blocks
}

fn flush_paragraph(blocks: &mut Vec<MdBlock>, paragraph_lines: &mut Vec<String>) {
    if paragraph_lines.is_empty() {
        return;
    }
    let joined = paragraph_lines.join(" ");
    paragraph_lines.clear();
    let spans = parse_inline(&joined, InlineStyle::default());
    if !spans.is_empty() {
        blocks.push(MdBlock::Paragraph(spans));
    }
}

fn fence_language(trimmed: &str) -> Option<String> {
    trimmed
        .strip_prefix("```")
        .or_else(|| trimmed.strip_prefix("~~~"))
        .map(|rest| rest.trim().to_string())
}

fn is_rule(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|ch| ch == '-')
            || compact.chars().all(|ch| ch == '*')
            || compact.chars().all(|ch| ch == '_'))
}

fn heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
    if (1..=6).contains(&hashes) {
        let rest = &trimmed[hashes..];
        if let Some(content) = rest.strip_prefix(' ') {
            return Some((hashes as u8, content.trim()));
        }
    }
    None
}

fn list_item(trimmed: &str) -> Option<(String, &str)> {
    for prefix in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some(("•".into(), rest.trim()));
        }
    }
    let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &trimmed[digits..];
        if let Some(content) = rest.strip_prefix(". ") {
            return Some((format!("{}.", &trimmed[..digits]), content.trim()));
        }
        if let Some(content) = rest.strip_prefix(") ") {
            return Some((format!("{})", &trimmed[..digits]), content.trim()));
        }
    }
    None
}

fn parse_inline(input: &str, style: InlineStyle) -> Vec<MdSpan> {
    let chars: Vec<char> = input.chars().collect();
    let mut spans: Vec<MdSpan> = Vec::new();
    let mut plain = String::new();
    let mut index = 0usize;

    fn push_span(spans: &mut Vec<MdSpan>, span: MdSpan) {
        if span.text.is_empty() {
            return;
        }
        if let Some(last) = spans.last_mut() {
            if last.bold == span.bold
                && last.italic == span.italic
                && last.code == span.code
                && last.math == span.math
            {
                last.text.push_str(&span.text);
                return;
            }
        }
        spans.push(span);
    }

    fn flush_plain(spans: &mut Vec<MdSpan>, plain: &mut String, style: InlineStyle) {
        if !plain.is_empty() {
            push_span(
                spans,
                MdSpan {
                    text: std::mem::take(plain),
                    bold: style.bold,
                    italic: style.italic,
                    code: false,
                    math: false,
                },
            );
        }
    }

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' {
            if let Some(next) = chars.get(index + 1) {
                plain.push(*next);
                index += 2;
                continue;
            }
        }
        if ch == '$' {
            let is_display = chars.get(index + 1) == Some(&'$');
            let delimiter = if is_display { 2 } else { 1 };
            let start = index + delimiter;
            let mut end = start;
            let mut closing = None;
            while end < chars.len() {
                if chars[end] == '\\' {
                    end += 2;
                    continue;
                }
                if chars[end] == '$' {
                    if is_display {
                        if chars.get(end + 1) == Some(&'$') {
                            closing = Some(end);
                            break;
                        }
                    } else {
                        closing = Some(end);
                        break;
                    }
                }
                if !is_display && chars[end] == '\n' && end - start > 120 {
                    break;
                }
                end += 1;
            }
            if let Some(end_index) = closing {
                flush_plain(&mut spans, &mut plain, style);
                let raw: String = chars[start..end_index].iter().collect();
                let converted = latex_to_unicode(&raw);
                push_span(
                    &mut spans,
                    MdSpan {
                        text: formatted_math(&converted, is_display),
                        bold: style.bold,
                        italic: false,
                        code: false,
                        math: true,
                    },
                );
                index = end_index + delimiter;
                continue;
            }
        }
        if ch == '`' {
            if let Some(end) = chars[index + 1..].iter().position(|c| *c == '`') {
                let end_index = index + 1 + end;
                flush_plain(&mut spans, &mut plain, style);
                let raw: String = chars[index + 1..end_index].iter().collect();
                push_span(
                    &mut spans,
                    MdSpan {
                        text: raw,
                        bold: style.bold,
                        italic: style.italic,
                        code: true,
                        math: false,
                    },
                );
                index = end_index + 1;
                continue;
            }
        }
        if ch == '[' {
            if let Some(close) = chars[index + 1..].iter().position(|c| *c == ']') {
                let close_index = index + 1 + close;
                if chars.get(close_index + 1) == Some(&'(') {
                    if let Some(paren_close) =
                        chars[close_index + 2..].iter().position(|c| *c == ')')
                    {
                        let link_text: String = chars[index + 1..close_index].iter().collect();
                        let inner = parse_inline(&link_text, style);
                        flush_plain(&mut spans, &mut plain, style);
                        for span in inner {
                            push_span(&mut spans, span);
                        }
                        index = close_index + 2 + paren_close + 1;
                        continue;
                    }
                }
            }
        }
        if ch == '*' && chars.get(index + 1) == Some(&'*') {
            if let Some(end) = find_double_marker(&chars, index + 2, '*') {
                flush_plain(&mut spans, &mut plain, style);
                let inner: String = chars[index + 2..end].iter().collect();
                let inner_spans = parse_inline(
                    &inner,
                    InlineStyle {
                        bold: true,
                        italic: style.italic,
                    },
                );
                for span in inner_spans {
                    push_span(&mut spans, span);
                }
                index = end + 2;
                continue;
            }
        }
        if ch == '_' && chars.get(index + 1) == Some(&'_') {
            if let Some(end) = find_double_marker(&chars, index + 2, '_') {
                flush_plain(&mut spans, &mut plain, style);
                let inner: String = chars[index + 2..end].iter().collect();
                let inner_spans = parse_inline(
                    &inner,
                    InlineStyle {
                        bold: true,
                        italic: style.italic,
                    },
                );
                for span in inner_spans {
                    push_span(&mut spans, span);
                }
                index = end + 2;
                continue;
            }
        }
        if ch == '*' || ch == '_' {
            let prev_is_word = index > 0 && chars[index - 1].is_alphanumeric();
            let next_is_space = chars
                .get(index + 1)
                .map(|c| c.is_whitespace())
                .unwrap_or(true);
            if ch == '_' && prev_is_word {
                plain.push(ch);
                index += 1;
                continue;
            }
            if !next_is_space {
                let mut end = index + 1;
                let mut closing = None;
                while end < chars.len() {
                    if chars[end] == ch {
                        closing = Some(end);
                        break;
                    }
                    end += 1;
                }
                if let Some(end_index) = closing {
                    let prev_close = if end_index > 0 {
                        chars[end_index - 1]
                    } else {
                        ' '
                    };
                    if !prev_close.is_whitespace() {
                        flush_plain(&mut spans, &mut plain, style);
                        let inner: String = chars[index + 1..end_index].iter().collect();
                        let inner_spans = parse_inline(
                            &inner,
                            InlineStyle {
                                bold: style.bold,
                                italic: true,
                            },
                        );
                        for span in inner_spans {
                            push_span(&mut spans, span);
                        }
                        index = end_index + 1;
                        continue;
                    }
                }
            }
        }
        plain.push(ch);
        index += 1;
    }
    flush_plain(&mut spans, &mut plain, style);
    spans
}

fn find_double_marker(chars: &[char], start: usize, marker: char) -> Option<usize> {
    let mut index = start;
    while index + 1 < chars.len() {
        if chars[index] == marker && chars[index + 1] == marker {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn formatted_math(converted: &str, display: bool) -> String {
    if display {
        format!("\n  {converted}\n")
    } else {
        converted.to_string()
    }
}

/// Plain text preview used for compact lists/cards.
pub fn plain_preview(markdown: &str, max_chars: usize) -> String {
    let blocks = parse_markdown(markdown);
    let mut out = String::new();
    for block in blocks {
        let text = match block {
            MdBlock::Paragraph(spans)
            | MdBlock::Heading { spans, .. }
            | MdBlock::ListItem { spans, .. }
            | MdBlock::Quote(spans) => spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<Vec<_>>()
                .join(""),
            MdBlock::CodeBlock { code, .. } => code.lines().next().unwrap_or("").to_string(),
            MdBlock::Rule => String::new(),
        };
        if text.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(text.trim());
        if out.chars().count() >= max_chars {
            break;
        }
    }
    if out.chars().count() > max_chars {
        let truncated: String = out.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", truncated.trim_end())
    } else {
        out
    }
}
