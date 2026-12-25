//! Convert structured OCR blocks into Markdown with preserved LaTeX and warnings.
//! Ported from the Python formatter to preserve reading order and warning behavior.

use serde_json::Value;

use larpy_core::models::{ExtractionBlock, ExtractionWarning};
use larpy_core::LarpyError;

pub const DEFAULT_LOW_CONFIDENCE: f64 = 0.6;

#[derive(Debug, Clone)]
pub struct FormattedExtraction {
    pub markdown: String,
    pub blocks: Vec<ExtractionBlock>,
    pub warnings: Vec<ExtractionWarning>,
    pub low_confidence_threshold: f64,
    pub min_confidence: Option<f64>,
    pub uncertain_count: usize,
}

fn safe_confidence(value: Option<&Value>) -> Option<f64> {
    let number = value.and_then(Value::as_f64)?;
    if !number.is_finite() {
        return None;
    }
    Some(number.clamp(0.0, 1.0))
}

fn bbox_from_position(value: Option<&Value>) -> Option<[f64; 4]> {
    let points = value?.as_array()?;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for point in points {
        let coords = point.as_array()?;
        if coords.len() < 2 {
            continue;
        }
        if let (Some(x), Some(y)) = (coords[0].as_f64(), coords[1].as_f64()) {
            xs.push(x);
            ys.push(y);
        }
    }
    if xs.is_empty() || ys.is_empty() {
        return None;
    }
    let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some([min_x, min_y, max_x, max_y])
}

fn raw_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

pub fn normalize_ocr_blocks(raw_blocks: &[Value]) -> Vec<ExtractionBlock> {
    let mut blocks = Vec::new();
    for raw in raw_blocks {
        let Some(object) = raw.as_object() else {
            continue;
        };
        let raw_type = object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .trim()
            .to_ascii_lowercase();
        let text = raw_text(object.get("text"));
        let line_number = object.get("line_number").and_then(Value::as_i64);
        let confidence = safe_confidence(object.get("score"));
        let bbox = bbox_from_position(object.get("position"));
        let (kind, latex) = match raw_type.as_str() {
            "text" => ("text", None),
            "embedding" => ("inline_formula", Some(text.clone())),
            "isolated" => ("display_formula", Some(text.clone())),
            other => (
                "unknown",
                if other == "formula" || other == "embed" {
                    Some(text.clone())
                } else {
                    None
                },
            ),
        };
        blocks.push(ExtractionBlock {
            order: blocks.len(),
            line_number,
            kind: kind.to_string(),
            text,
            latex,
            confidence,
            bbox,
        });
    }
    blocks
}

pub fn format_ocr_blocks(
    raw_blocks: &[Value],
    low_confidence_threshold: f64,
) -> FormattedExtraction {
    let blocks = normalize_ocr_blocks(raw_blocks);
    format_normalized_blocks(blocks, low_confidence_threshold)
}

pub fn format_blocks(
    blocks: Vec<ExtractionBlock>,
    low_confidence_threshold: f64,
) -> FormattedExtraction {
    format_normalized_blocks(blocks, low_confidence_threshold)
}

fn snippet(text: &str, limit: usize) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= limit {
        compact
    } else {
        let truncated: String = compact.chars().take(limit.saturating_sub(1)).collect();
        format!("{}…", truncated.trim_end())
    }
}

fn escape_text_for_markdown(text: &str) -> String {
    text.replace('$', "\\$")
}

fn append_inline_piece(mut current: String, piece: &str) -> String {
    if piece.is_empty() {
        return current;
    }
    if current.is_empty() {
        return piece.to_string();
    }
    let first = piece.chars().next().unwrap_or_default();
    if ",.;:!?)]}%".contains(first) {
        current.push_str(piece);
        return current;
    }
    if current
        .chars()
        .last()
        .map(|ch| matches!(ch, ' ' | '\n' | '(' | '[' | '{' | '$'))
        .unwrap_or(false)
    {
        current.push_str(piece);
        return current;
    }
    current.push(' ');
    current.push_str(piece);
    current
}

fn is_list_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if ["- ", "* ", "+ "]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
    {
        return true;
    }
    let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    let rest = &trimmed[digits..];
    rest.starts_with(". ") || rest.starts_with(") ")
}

fn is_heading_line(line: &str) -> bool {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

fn line_style(line: &str) -> &'static str {
    let trimmed = line.trim_start();
    let leading = line.len() - trimmed.len();
    if is_list_line(line) {
        "list"
    } else if leading <= 3 && is_heading_line(trimmed) {
        "heading"
    } else if leading <= 3 && trimmed.starts_with('>') {
        "quote"
    } else {
        "text"
    }
}

struct LineGroup {
    line_number: Option<i64>,
    blocks: Vec<usize>,
}

fn group_lines(blocks: &[ExtractionBlock]) -> Vec<LineGroup> {
    let mut groups: Vec<LineGroup> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if block.text.is_empty() && block.kind != "text" {
            continue;
        }
        match groups.last_mut() {
            Some(current)
                if block.line_number.is_some()
                    && current.line_number.is_some()
                    && block.line_number == current.line_number =>
            {
                current.blocks.push(index);
            }
            _ => groups.push(LineGroup {
                line_number: block.line_number,
                blocks: vec![index],
            }),
        }
    }
    groups
}

fn format_normalized_blocks(
    blocks: Vec<ExtractionBlock>,
    low_confidence_threshold: f64,
) -> FormattedExtraction {
    let mut warnings: Vec<ExtractionWarning> = Vec::new();
    let mut confidences: Vec<f64> = Vec::new();
    for block in &blocks {
        if let Some(confidence) = block.confidence {
            confidences.push(confidence);
            if confidence < low_confidence_threshold && !block.text.is_empty() {
                warnings.push(ExtractionWarning {
                    kind: "low_confidence".into(),
                    message: format!(
                        "Low OCR confidence ({confidence:.2}) — review this {}.",
                        if block.is_formula() {
                            "formula"
                        } else {
                            "text"
                        }
                    ),
                    order: Some(block.order),
                    line_number: block.line_number,
                    confidence: Some(confidence),
                    snippet: snippet(&block.text, 80),
                });
            }
        }
        if block.kind == "unknown" && !block.text.is_empty() {
            warnings.push(ExtractionWarning {
                kind: "unknown_block".into(),
                message: "Unrecognized block type — verify this region manually.".into(),
                order: Some(block.order),
                line_number: block.line_number,
                confidence: block.confidence,
                snippet: snippet(&block.text, 80),
            });
        }
    }

    let mut paragraphs: Vec<String> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut paragraph_style = "text".to_string();

    fn flush_paragraph(
        paragraphs: &mut Vec<String>,
        current_lines: &mut Vec<String>,
        paragraph_style: &mut String,
    ) {
        if current_lines.is_empty() {
            *paragraph_style = "text".into();
            return;
        }
        let merged = if paragraph_style == "list" {
            current_lines.join("\n")
        } else {
            let mut merged = String::new();
            for line in current_lines.iter() {
                if merged.is_empty() {
                    merged = line.clone();
                } else if merged.ends_with('-')
                    && line.chars().next().map(char::is_lowercase).unwrap_or(false)
                {
                    merged.pop();
                    merged.push_str(line);
                } else {
                    merged.push(' ');
                    merged.push_str(line);
                }
            }
            merged
        };
        let trimmed = merged.trim();
        if !trimmed.is_empty() {
            paragraphs.push(trimmed.to_string());
        }
        current_lines.clear();
        *paragraph_style = "text".into();
    }

    let mut previous_line_box: Option<[f64; 4]> = None;
    for group in group_lines(&blocks) {
        let significant: Vec<&ExtractionBlock> = group
            .blocks
            .iter()
            .map(|index| &blocks[*index])
            .filter(|block| !block.text.is_empty())
            .collect();
        if significant.is_empty() {
            continue;
        }
        let display_blocks: Vec<&&ExtractionBlock> = significant
            .iter()
            .filter(|block| block.kind == "display_formula")
            .collect();
        if !display_blocks.is_empty() && display_blocks.len() == significant.len() {
            flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
            previous_line_box = None;
            for block in display_blocks {
                let raw = block.latex.as_deref().unwrap_or(&block.text);
                let latex = raw.trim().trim_matches('$').trim();
                if !latex.is_empty() {
                    paragraphs.push(format!("$$\n{latex}\n$$"));
                }
            }
            continue;
        }

        let mut line = String::new();
        let mut box_parts: Vec<[f64; 4]> = Vec::new();
        let mut emitted_display = false;
        for block in &significant {
            if let Some(bbox) = block.bbox {
                box_parts.push(bbox);
            }
            if block.kind == "display_formula" {
                flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
                previous_line_box = None;
                let raw = block.latex.as_deref().unwrap_or(&block.text);
                let latex = raw.trim().trim_matches('$').trim();
                if !latex.is_empty() {
                    paragraphs.push(format!("$$\n{latex}\n$$"));
                }
                emitted_display = true;
                continue;
            }
            if block.kind == "inline_formula" {
                let raw = block.latex.as_deref().unwrap_or(&block.text);
                let latex = raw.trim();
                if !latex.is_empty() {
                    line = append_inline_piece(line, &format!("${latex}$"));
                }
            } else {
                line = append_inline_piece(line, &escape_text_for_markdown(&block.text));
            }
        }
        if emitted_display && line.trim().is_empty() {
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let line_box = if box_parts.is_empty() {
            None
        } else {
            Some([
                box_parts.iter().map(|b| b[0]).fold(f64::INFINITY, f64::min),
                box_parts.iter().map(|b| b[1]).fold(f64::INFINITY, f64::min),
                box_parts
                    .iter()
                    .map(|b| b[2])
                    .fold(f64::NEG_INFINITY, f64::max),
                box_parts
                    .iter()
                    .map(|b| b[3])
                    .fold(f64::NEG_INFINITY, f64::max),
            ])
        };
        let style = line_style(&line);
        let mut vertical_break = false;
        if let (Some(previous), Some(current)) = (previous_line_box, line_box) {
            let previous_height = (previous[3] - previous[1]).max(1.0);
            let vertical_gap = current[1] - previous[3];
            if vertical_gap > 10.0_f64.max(previous_height * 0.75) {
                vertical_break = true;
            }
        }
        if vertical_break {
            flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
        }
        if style == "list" {
            if paragraph_style != "list" {
                flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
            }
            paragraph_style = "list".into();
            current_lines.push(line.trim().to_string());
            previous_line_box = None;
        } else if style == "heading" || style == "quote" {
            flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
            paragraphs.push(line.trim().to_string());
            previous_line_box = None;
        } else {
            if paragraph_style != "text" {
                flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
            }
            paragraph_style = "text".into();
            current_lines.push(line.trim().to_string());
            previous_line_box = line_box;
        }
    }
    flush_paragraph(&mut paragraphs, &mut current_lines, &mut paragraph_style);
    let markdown = paragraphs.join("\n\n").trim().to_string();
    let min_confidence = confidences.into_iter().reduce(f64::min);
    let uncertain_count = warnings
        .iter()
        .filter(|warning| warning.kind == "low_confidence")
        .count();
    FormattedExtraction {
        markdown,
        blocks,
        warnings,
        low_confidence_threshold,
        min_confidence,
        uncertain_count,
    }
}

/// Convenience for converting a worker JSON error-free result.
pub fn parse_worker_blocks(payload: &Value) -> Result<Vec<Value>, LarpyError> {
    payload
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| LarpyError::Ocr("Local OCR returned an unexpected result format.".into()))
}
