//! Native-friendly LaTeX formatting for Reader previews and chat messages.
//!
//! This is intentionally a lightweight, CPU-only formatter (not a TeX engine):
//! it turns common LaTeX commands into readable Unicode typography for the
//! native desktop UI. Unsupported commands degrade to readable text rather than
//! silently disappearing.

fn command_symbol(command: &str) -> Option<String> {
    if matches!(
        command,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "log"
            | "ln"
            | "exp"
            | "lim"
            | "max"
            | "min"
            | "det"
            | "deg"
    ) {
        return Some(command.to_string());
    }
    let symbol = match command {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "ο",
        "pi" | "varpi" => "π",
        "rho" | "varrho" => "ρ",
        "sigma" | "varsigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "cdot" | "times" => "×",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "propto" => "∝",
        "infty" => "∞",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "oint" => "∮",
        "partial" => "∂",
        "nabla" => "∇",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "iff" | "Leftrightarrow" => "⇔",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "supset" => "⊃",
        "cup" => "∪",
        "cap" => "∩",
        "forall" => "∀",
        "exists" => "∃",
        "emptyset" | "varnothing" => "∅",
        "cdots" => "⋯",
        "ldots" | "dots" => "…",
        "quad" | "qquad" => "  ",
        _ => return None,
    };
    Some(symbol.to_string())
}

fn looks_like_symbol(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.chars().count() > 1 {
        return false;
    }
    let ch = trimmed.chars().next().unwrap_or(' ');
    ch.is_ascii_alphanumeric() || "\u{0370}-\u{03ff}∞∑∫√".contains(ch) || ch == 'π'
}

fn wrap_group(text: &str) -> String {
    let trimmed = text.trim();
    if looks_like_symbol(trimmed) {
        trimmed.to_string()
    } else {
        format!("({trimmed})")
    }
}

fn superscript_char(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'x' => 'ˣ',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'k' => 'ᵏ',
        'm' => 'ᵐ',
        't' => 'ᵗ',
        _ => return None,
    })
}

fn subscript_char(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        _ => return None,
    })
}

fn map_scripts(text: &str, mapper: fn(char) -> Option<char>) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(String::new());
    }
    let mapped: Option<String> = trimmed.chars().map(mapper).collect();
    mapped
}

struct LatexFormatter<'a> {
    chars: Vec<char>,
    pos: usize,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> LatexFormatter<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            _marker: std::marker::PhantomData,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn read_group(&mut self) -> String {
        self.skip_spaces();
        match self.peek() {
            Some('{') => {
                self.pos += 1;
                let mut depth = 1usize;
                let mut raw = String::new();
                while let Some(ch) = self.next() {
                    match ch {
                        '{' => {
                            depth += 1;
                            raw.push(ch);
                        }
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            raw.push(ch);
                        }
                        _ => raw.push(ch),
                    }
                }
                format_latex(&raw)
            }
            Some(_) => {
                let ch = self.next().unwrap_or_default();
                format_latex(&ch.to_string())
            }
            None => String::new(),
        }
    }

    fn read_command_name(&mut self) -> String {
        let mut name = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphabetic() {
                name.push(ch);
                self.pos += 1;
            } else {
                break;
            }
        }
        name
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(' ') | Some('\t') | Some('\n')) {
            self.pos += 1;
        }
    }
}

fn format_latex(input: &str) -> String {
    let mut formatter = LatexFormatter::new(input);
    let mut out = String::new();
    while let Some(ch) = formatter.next() {
        match ch {
            '\\' => {
                let Some(next) = formatter.peek() else {
                    break;
                };
                if !next.is_ascii_alphabetic() {
                    formatter.pos += 1;
                    match next {
                        ',' | ';' | ':' | '!' | ' ' => out.push(' '),
                        '\\' => out.push(' '),
                        '$' | '%' | '&' | '#' | '_' | '{' | '}' => out.push(next),
                        _ => out.push(next),
                    }
                    continue;
                }
                let name = formatter.read_command_name();
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let numerator = formatter.read_group();
                        let denominator = formatter.read_group();
                        out.push_str(&format!(
                            "{}/{}",
                            wrap_group(&numerator),
                            wrap_group(&denominator)
                        ));
                    }
                    "sqrt" => {
                        let mut index = String::new();
                        if formatter.peek() == Some('[') {
                            formatter.pos += 1;
                            let mut raw = String::new();
                            while let Some(c) = formatter.next() {
                                if c == ']' {
                                    break;
                                }
                                raw.push(c);
                            }
                            index = format_latex(&raw);
                        }
                        let body = formatter.read_group();
                        if index.is_empty() {
                            out.push_str(&format!("√{}", wrap_group(&body)));
                        } else {
                            out.push_str(&format!(
                                "{}√{}",
                                superscript_or_caret(&index),
                                wrap_group(&body)
                            ));
                        }
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" | "textbf"
                    | "textit" | "mbox" => {
                        let body = formatter.read_group();
                        out.push_str(&body);
                    }
                    "left" | "right" | "big" | "Big" | "bigg" | "Bigg" => {
                        formatter.skip_spaces();
                        if let Some(delimiter) = formatter.peek() {
                            if delimiter == '\\' {
                                continue;
                            }
                            if ".()[]|".contains(delimiter) {
                                formatter.pos += 1;
                                if delimiter != '.' {
                                    out.push(delimiter);
                                }
                            }
                        }
                    }
                    "begin" | "end" => {
                        let _ = formatter.read_group();
                    }
                    "overline" => {
                        let body = formatter.read_group();
                        out.push_str(&body);
                        out.push('\u{0305}');
                    }
                    "hat" => {
                        let body = formatter.read_group();
                        out.push_str(&body);
                        out.push('\u{0302}');
                    }
                    "vec" => {
                        let body = formatter.read_group();
                        out.push_str(&body);
                        out.push('\u{20d7}');
                    }
                    _ => {
                        if let Some(symbol) = command_symbol(&name) {
                            out.push_str(&symbol);
                        } else {
                            // Preserve unknown command names as readable text.
                            out.push_str(&name);
                        }
                    }
                }
            }
            '^' | '_' => {
                let is_sup = ch == '^';
                formatter.skip_spaces();
                if formatter.peek() == Some('{') {
                    formatter.pos += 1;
                    let mut depth = 1usize;
                    let mut raw = String::new();
                    while let Some(c) = formatter.next() {
                        match c {
                            '{' => {
                                depth += 1;
                                raw.push(c);
                            }
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                                raw.push(c);
                            }
                            _ => raw.push(c),
                        }
                    }
                    let formatted = format_latex(&raw);
                    let mapped = if is_sup {
                        map_scripts(&formatted, superscript_char)
                    } else {
                        map_scripts(&formatted, subscript_char)
                    };
                    match mapped {
                        Some(text) => out.push_str(&text),
                        None => {
                            if is_sup {
                                out.push_str(&format!("^({formatted})"));
                            } else {
                                out.push_str(&format!("_({formatted})"));
                            }
                        }
                    }
                } else {
                    let token = formatter.next().unwrap_or_default().to_string();
                    let mapped = if is_sup {
                        map_scripts(&token, superscript_char)
                    } else {
                        map_scripts(&token, subscript_char)
                    };
                    match mapped {
                        Some(text) if !text.is_empty() => out.push_str(&text),
                        _ => {
                            if is_sup {
                                out.push('^');
                            } else {
                                out.push('_');
                            }
                            out.push_str(&token);
                        }
                    }
                }
            }
            '{' | '}' => {}
            '~' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn superscript_or_caret(text: &str) -> String {
    map_scripts(text, superscript_char).unwrap_or_else(|| format!("^({text})"))
}

/// Convert a LaTeX fragment into readable Unicode text for native rendering.
pub fn latex_to_unicode(input: &str) -> String {
    let trimmed = input.trim().trim_matches('$').trim();
    format_latex(trimmed)
}

/// Replace inline and display math in Markdown with readable native formatting.
pub fn render_markdown_with_math(markdown: &str) -> String {
    let chars: Vec<char> = markdown.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' && chars.get(index + 1) == Some(&'$') {
            out.push('$');
            index += 2;
            continue;
        }
        if ch == '$' {
            let is_display = chars.get(index + 1) == Some(&'$');
            let delimiter_len = if is_display { 2 } else { 1 };
            let start = index + delimiter_len;
            let mut end = start;
            let mut found = None;
            while end < chars.len() {
                if chars[end] == '\\' {
                    end += 2;
                    continue;
                }
                if chars[end] == '$' {
                    if is_display {
                        if chars.get(end + 1) == Some(&'$') {
                            found = Some(end);
                            break;
                        }
                    } else {
                        found = Some(end);
                        break;
                    }
                }
                if !is_display && chars[end] == '\n' && end - start > 120 {
                    break;
                }
                end += 1;
            }
            if let Some(end_index) = found {
                let raw: String = chars[start..end_index].iter().collect();
                let converted = latex_to_unicode(&raw);
                if is_display {
                    out.push('\n');
                    out.push_str("  ");
                    out.push_str(&converted);
                    out.push('\n');
                    index = end_index + 2;
                } else {
                    out.push_str(&converted);
                    index = end_index + 1;
                }
                continue;
            }
        }
        out.push(ch);
        index += 1;
    }
    out
}
