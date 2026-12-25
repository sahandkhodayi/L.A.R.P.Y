//! Native message bubbles and Markdown/math renderer.

use iced::widget::text::Span;
use iced::widget::{column, container, rich_text, row, text, Space};
use iced::{Alignment, Element, Font, Length};
use larpy_core::models::Role;

use crate::app::{App, Message, UiMessage};
use crate::markdown::{parse_markdown, MdBlock, MdSpan};
use crate::theme::{container_style, ButtonKind, Tokens};
use crate::widgets::{bold_font, small_btn};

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

fn rich_spans(spans: Vec<MdSpan>, tokens: Tokens, size: u16) -> Element<'static, Message> {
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
                    .color(tokens.text);
            }
            rendered
        })
        .collect();
    rich_text(converted).size(size).into()
}

fn render_block(block: MdBlock, tokens: Tokens, size: u16) -> Element<'static, Message> {
    match block {
        MdBlock::Paragraph(spans) => rich_spans(spans, tokens, size),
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
                    "code".to_string()
                } else {
                    language
                })
                .size(10)
                .color(tokens.muted)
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
                    text(code)
                        .size(12)
                        .font(Font::MONOSPACE)
                        .color(tokens.text_soft),
                ]
                .spacing(6),
            )
            .padding(11)
            .width(Length::Fill)
            .style(container_style(
                Some(tokens.code_bg),
                Some(tokens.border),
                8.0,
            ))
            .into()
        }
        MdBlock::ListItem { marker, spans } => row![
            text(marker)
                .size(size)
                .color(tokens.accent)
                .width(Length::Fixed(20.0)),
            rich_spans(spans, tokens, size),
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
            container(rich_spans(spans, tokens, size))
                .padding([6, 10])
                .width(Length::Fill)
                .style(container_style(
                    Some(tokens.surface2),
                    Some(tokens.border),
                    6.0,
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

pub fn message_bubble(app: &App, message: &UiMessage, index: usize) -> Element<'static, Message> {
    let t = app.tokens();
    let is_user = message.role == Role::User;
    let role_label = if is_user { "You" } else { "L.A.R.P.Y." };
    let mut header = row![
        text(role_label)
            .size(11)
            .color(if is_user { t.user_accent } else { t.accent })
            .font(bold_font()),
        Space::with_width(8),
    ]
    .align_y(Alignment::Center);
    if let Some(label) = &message.source_label {
        header = header.push(
            container(
                text(format!("Page context · {label}"))
                    .size(10)
                    .color(t.accent_soft),
            )
            .padding([2, 7])
            .style(container_style(
                Some(t.accent_dim),
                Some(t.border_accent),
                7.0,
            )),
        );
        header = header.push(Space::with_width(8));
    }
    if message.partial_not_saved {
        header = header.push(
            container(text("partial · not saved").size(10).color(t.amber))
                .padding([2, 7])
                .style(container_style(Some(t.amber_dim), Some(t.amber), 7.0)),
        );
        header = header.push(Space::with_width(8));
    }
    if message.streaming {
        header = header.push(
            container(text("generating…").size(10).color(t.blue))
                .padding([2, 7])
                .style(container_style(Some(t.blue_dim), Some(t.blue), 7.0)),
        );
        header = header.push(Space::with_width(8));
    }
    header = header.push(Space::with_width(6));
    header = header.push(text(message.timestamp.clone()).size(10).color(t.faint));
    header = header.push(iced::widget::horizontal_space());
    if !message.content.is_empty() {
        header = header.push(small_btn(
            "Copy",
            ButtonKind::Ghost,
            t,
            Some(Message::CopyText(message.content.clone())),
        ));
    }

    let body: Element<'static, Message> = if let Some(label) = &message.source_label {
        let preview = if message.content.chars().count() > 320 {
            message.content.chars().take(319).collect::<String>() + "…"
        } else {
            message.content.clone()
        };
        column![
            text(label.clone()).size(11).color(t.text_soft),
            text(preview).size(12).color(t.text_soft),
            text("OCR text framed as untrusted page context for the text-only model.")
                .size(10)
                .color(t.muted),
        ]
        .spacing(4)
        .into()
    } else if is_user {
        text(message.content.clone()).size(13).color(t.text).into()
    } else {
        markdown_view(
            &message.content,
            t,
            13,
            message.streaming,
            app.animation_phase,
        )
    };

    let bubble = container(column![header, Space::with_height(7), body].width(Length::Fill))
        .padding(13)
        .width(Length::FillPortion(if is_user { 8 } else { 9 }))
        .max_width(if is_user { 720.0 } else { 860.0 })
        .style(if is_user {
            container_style(
                Some(t.user_dim),
                Some(iced::Color::from_rgba(0.54, 0.71, 1.0, 0.22)),
                10.0,
            )
        } else {
            container_style(Some(t.surface1), Some(t.border), 10.0)
        });
    let key = format!("message-{index}");
    let _ = key;
    if is_user {
        row![
            Space::new(Length::FillPortion(2), Length::Fixed(0.0)),
            bubble,
        ]
        .width(Length::Fill)
        .into()
    } else {
        row![
            bubble,
            Space::new(Length::FillPortion(1), Length::Fixed(0.0)),
        ]
        .width(Length::Fill)
        .into()
    }
}

/// Compact copy of the rendered markdown for Reader preview.
pub fn reader_preview(markdown: &str, tokens: Tokens) -> Element<'static, Message> {
    markdown_view(markdown, tokens, 13, false, 0.0)
}
