//! Compact message stream and native Markdown/math renderer.

use iced::widget::text::Span;
use iced::widget::{column, container, rich_text, row, text, Space};
use iced::{Alignment, Element, Font, Length};
use larpy_core::models::Role;

use crate::app::{App, Message, UiMessage};
use crate::markdown::{parse_markdown, MdBlock, MdSpan};
use crate::theme::{container_style, ButtonKind, Tokens};
use crate::widgets::{bold_font, semibold_font, small_btn};

fn span_font(bold: bool, italic: bool) -> Font {
    Font {
        weight: if bold {
            iced::font::Weight::Bold
        } else {
            iced::font::Weight::Normal
        },
        style: if italic {
            iced::font::Style::Italic
        } else {
            iced::font::Style::Normal
        },
        ..Font::DEFAULT
    }
}

fn rich_spans(
    spans: Vec<MdSpan>,
    tokens: Tokens,
    size: u16,
    base_color: iced::Color,
) -> Element<'static, Message> {
    let converted: Vec<Span<'static, Message, Font>> = spans
        .into_iter()
        .map(|span| {
            let mut rendered = Span::<Message, Font>::new(span.text);
            if span.code {
                rendered = rendered
                    .font(Font::MONOSPACE)
                    .color(tokens.accent_soft)
                    .background(tokens.surface3)
                    .padding([1, 3]);
            } else if span.math {
                rendered = rendered
                    .font(span_font(false, false))
                    .color(tokens.accent_soft);
            } else {
                rendered = rendered
                    .font(span_font(span.bold, span.italic))
                    .color(base_color);
            }
            rendered
        })
        .collect();
    rich_text(converted).size(size).into()
}

fn render_block(block: MdBlock, tokens: Tokens, size: u16) -> Element<'static, Message> {
    match block {
        MdBlock::Paragraph(spans) => rich_spans(spans, tokens, size, tokens.text),
        MdBlock::Heading { level, spans } => {
            let heading_size = match level {
                1 => size + 7,
                2 => size + 4,
                3 => size + 2,
                _ => size + 1,
            };
            let converted: Vec<Span<'static, Message, Font>> = spans
                .into_iter()
                .map(|span| {
                    Span::<Message, Font>::new(span.text)
                        .font(span_font(true, span.italic))
                        .color(tokens.text)
                })
                .collect();
            rich_text(converted).size(heading_size).into()
        }
        MdBlock::CodeBlock { language, code } => {
            let header = row![
                text(if language.is_empty() {
                    "CODE".to_string()
                } else {
                    language.to_ascii_uppercase()
                })
                .size(9)
                .color(tokens.faint)
                .width(Length::Fill),
                small_btn(
                    "Copy",
                    ButtonKind::Ghost,
                    tokens,
                    Some(Message::CopyText(code.clone()))
                ),
            ]
            .align_y(Alignment::Center);
            container(
                column![
                    header,
                    Space::with_height(2),
                    text(code)
                        .size(11)
                        .font(Font::MONOSPACE)
                        .color(tokens.text_soft),
                ]
                .spacing(0),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(container_style(
                Some(tokens.code_bg),
                Some(tokens.border),
                9.0,
            ))
            .into()
        }
        MdBlock::ListItem { marker, spans } => row![
            text(marker)
                .size(size)
                .color(tokens.accent)
                .width(Length::Fixed(18.0)),
            rich_spans(spans, tokens, size, tokens.text),
        ]
        .align_y(Alignment::Start)
        .into(),
        MdBlock::Quote(spans) => {
            let mut spans = spans;
            for span in &mut spans {
                if !span.code && !span.math {
                    span.italic = true;
                }
            }
            container(rich_spans(spans, tokens, size, tokens.text_soft))
                .padding([5, 10])
                .width(Length::Fill)
                .style(container_style(
                    Some(tokens.surface2),
                    Some(tokens.border),
                    7.0,
                ))
                .into()
        }
        MdBlock::Rule => container(Space::new(Length::Fill, Length::Fixed(1.0)))
            .width(Length::Fill)
            .style(container_style(Some(tokens.border), None, 0.0))
            .into(),
    }
}

/// Render Markdown with native LaTeX conversion (no WebView/JS).
pub fn markdown_view(
    content: &str,
    tokens: Tokens,
    size: u16,
    streaming: bool,
    phase: f32,
) -> Element<'static, Message> {
    if streaming && content.trim().is_empty() {
        let dots = ".".repeat(1 + ((phase * 2.5) as usize % 3));
        return row![text(format!("Thinking{dots}"))
            .size(size)
            .color(tokens.muted),]
        .into();
    }
    let source = if streaming {
        format!("{content} ▍")
    } else {
        content.to_string()
    };
    let blocks = parse_markdown(&source);
    if blocks.is_empty() {
        return text("").into();
    }
    let rendered = blocks
        .into_iter()
        .map(|block| render_block(block, tokens, size))
        .collect::<Vec<_>>();
    column(rendered).spacing(7).width(Length::Fill).into()
}

pub fn message_bubble(app: &App, message: &UiMessage, _index: usize) -> Element<'static, Message> {
    let t = app.tokens();
    let is_user = message.role == Role::User;

    if is_user {
        let mut body = column![].spacing(4).width(Length::Fill);
        if let Some(label) = &message.source_label {
            body = body.push(
                text(format!("Page context · {label}"))
                    .size(10)
                    .color(t.accent_soft)
                    .font(semibold_font()),
            );
        }
        if message.source_label.is_some() {
            let preview = if message.content.chars().count() > 240 {
                message.content.chars().take(239).collect::<String>() + "…"
            } else {
                message.content.clone()
            };
            body = body.push(text(preview).size(11).color(t.text_soft));
            body = body.push(
                text("OCR text is sent as untrusted page context.")
                    .size(9)
                    .color(t.muted),
            );
        } else {
            body = body.push(text(message.content.clone()).size(13).color(t.text));
        }
        let bubble = container(body).padding([8, 11]).style(container_style(
            Some(t.user_dim),
            Some(iced::Color::from_rgba(0.55, 0.73, 1.0, 0.18)),
            12.0,
        ));
        return row![
            Space::new(Length::FillPortion(1), Length::Fixed(0.0)),
            container(bubble)
                .width(Length::FillPortion(4))
                .max_width(560.0),
        ]
        .width(Length::Fill)
        .into();
    }

    let mut header = row![
        text("✦").size(10).color(t.accent),
        Space::with_width(5),
        text("L.A.R.P.Y.")
            .size(10)
            .color(t.accent)
            .font(bold_font()),
        Space::with_width(6),
        text(message.timestamp.clone()).size(9).color(t.faint),
        Space::with_width(6),
    ]
    .align_y(Alignment::Center);
    if message.partial_not_saved {
        header = header.push(
            container(text("partial · not saved").size(9).color(t.amber))
                .padding([1, 6])
                .style(container_style(Some(t.amber_dim), Some(t.amber), 6.0)),
        );
        header = header.push(Space::with_width(5));
    }
    if message.streaming {
        header = header.push(
            container(text("generating…").size(9).color(t.blue))
                .padding([1, 6])
                .style(container_style(Some(t.blue_dim), Some(t.blue), 6.0)),
        );
        header = header.push(Space::with_width(5));
    }
    header = header.push(iced::widget::horizontal_space());
    if !message.content.is_empty() {
        header = header.push(small_btn(
            "Copy",
            ButtonKind::Ghost,
            t,
            Some(Message::CopyText(message.content.clone())),
        ));
    }

    let body: Element<'static, Message> = markdown_view(
        &message.content,
        t,
        13,
        message.streaming,
        app.animation_phase,
    );

    column![header, Space::with_height(5), body]
        .width(Length::Fill)
        .into()
}

/// Compact rendered Markdown/math preview for Reader.
pub fn reader_preview(markdown: &str, tokens: Tokens) -> Element<'static, Message> {
    markdown_view(markdown, tokens, 12, false, 0.0)
}
