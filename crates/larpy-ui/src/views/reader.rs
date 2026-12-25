//! Focused compact Reader: capture/import → local preview/zoom → OCR →
//! editable extracted text + rendered math → study mode → explicit send.

use iced::widget::{
    button, column, container, horizontal_space, image, progress_bar, row, scrollable, text,
    text_editor, Space,
};
use iced::{Alignment, ContentFit, Element, Length};

use larpy_core::models::ReaderMode;

use crate::app::{App, Message, View};
use crate::backend::ReaderSummary;
use crate::mascot::mascot;
use crate::theme::{container_style, text_editor_style, ButtonKind, Tokens};
use crate::views::message::reader_preview;
use crate::widgets::{bold_font, btn, icon_btn, small_btn, status_dot, tool_btn};

pub fn view(app: &App) -> Element<'_, Message> {
    let content: Element<'_, Message> = if app.reader.show_saved {
        saved_pages_view(app)
    } else {
        let error = error_card(app);
        let busy = busy_card(app);
        let body: Element<'_, Message> = if app.reader.selected.is_some() {
            document_view(app)
        } else {
            empty_state(app)
        };
        column![error, busy, body]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    column![reader_toolbar(app), content]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn reader_toolbar(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let pages_active = app.reader.show_saved;
    container(
        row![
            icon_btn(
                "←",
                ButtonKind::Ghost,
                t,
                Some(Message::Navigate(View::Companion))
            ),
            Space::with_width(4),
            text("Reader").size(13).color(t.text).font(bold_font()),
            horizontal_space(),
            tool_btn(
                "▤",
                format!("Pages ({})", app.reader.summaries.len()),
                pages_active,
                t,
                Some(Message::ReaderToggleSaved),
            ),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .padding([6, 10])
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 0.0))
    .into()
}

fn error_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    match &app.reader.error {
        Some(error) => container(
            row![
                status_dot(t.error, 6.0),
                Space::with_width(7),
                text(error.clone())
                    .size(11)
                    .color(t.text_soft)
                    .width(Length::Fill),
                icon_btn("×", ButtonKind::Ghost, t, Some(Message::DismissBanner)),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([6, 10])
        .width(Length::Fill)
        .style(container_style(Some(t.error_dim), Some(t.error), 0.0))
        .into(),
        None => Space::with_height(0).into(),
    }
}

fn busy_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    if !app.reader.busy {
        return Space::with_height(0).into();
    }
    let value = if app.reduced_motion() {
        0.55
    } else {
        ((app.animation_phase * 0.55).sin() * 0.35 + 0.5).clamp(0.08, 0.92)
    };
    container(
        column![
            row![
                status_dot(t.blue, 6.0),
                Space::with_width(7),
                text(if app.reader.busy_label.is_empty() {
                    "Working…".to_string()
                } else {
                    app.reader.busy_label.clone()
                })
                .size(11)
                .color(t.text_soft),
            ]
            .align_y(Alignment::Center),
            Space::with_height(5),
            progress_bar(0.0..=1.0, value).width(Length::Fill),
        ]
        .width(Length::Fill),
    )
    .padding([7, 10])
    .width(Length::Fill)
    .style(container_style(Some(t.blue_dim), Some(t.blue), 0.0))
    .into()
}

fn empty_state(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let snapshot = app.reader.capabilities.as_ref();
    let capture_available = snapshot
        .map(|snap| snap.capabilities.capture_supported)
        .unwrap_or(false);
    let ocr = snapshot.map(|snap| &snap.capabilities.ocr);

    let (ocr_ready, ocr_title, ocr_detail) = match ocr {
        Some(ocr) => {
            if ocr.available {
                (
                    true,
                    format!(
                        "Local OCR ready · {}{}",
                        ocr.engine,
                        ocr.version
                            .as_deref()
                            .map(|v| format!(" {v}"))
                            .unwrap_or_default()
                    ),
                    ocr.install_hint.clone(),
                )
            } else {
                (
                    false,
                    "Local OCR unavailable".to_string(),
                    Some(format!(
                        "{}{}",
                        ocr.reason
                            .clone()
                            .unwrap_or_else(|| "No local OCR engine was found.".into()),
                        ocr.install_hint
                            .as_deref()
                            .map(|hint| format!(" {hint}"))
                            .unwrap_or_default()
                    )),
                )
            }
        }
        None => (false, "Checking local OCR…".into(), None),
    };

    let mut notes = column![].spacing(3);
    notes = notes.push(
        row![
            status_dot(if ocr_ready { t.success } else { t.amber }, 6.0),
            Space::with_width(6),
            text(ocr_title.clone())
                .size(11)
                .color(if ocr_ready { t.text_soft } else { t.amber }),
        ]
        .align_y(Alignment::Center),
    );
    if let Some(detail) = ocr_detail {
        if !detail.trim().is_empty() {
            notes = notes.push(text(detail).size(10).color(t.muted));
        }
    }
    if let Some(snap) = snapshot {
        for note in snap.capabilities.capture_notes.iter().take(2) {
            notes = notes.push(text(note.clone()).size(10).color(t.faint));
        }
    }
    notes = notes.push(
        text("You can always type or edit extracted text manually, even without OCR.")
            .size(10)
            .color(t.faint),
    );

    let mut actions = row![btn(
        "Import image",
        ButtonKind::Primary,
        t,
        Some(Message::ReaderOpenFilePicker)
    )]
    .spacing(6)
    .align_y(Alignment::Center);
    actions = actions.push(btn(
        "Capture & Read",
        ButtonKind::Secondary,
        t,
        (capture_available && !app.reader.busy).then_some(Message::ReaderCaptureScreen),
    ));
    if !app.reader.summaries.is_empty() {
        actions = actions.push(small_btn(
            format!("Saved pages ({})", app.reader.summaries.len()),
            ButtonKind::Ghost,
            t,
            Some(Message::ReaderToggleSaved),
        ));
    }

    container(
        container(
            column![
                mascot(
                    app.assistant_state,
                    app.animation_phase,
                    app.reduced_motion(),
                    t,
                    56.0
                ),
                Space::with_height(8),
                text("Read a page locally")
                    .size(16)
                    .color(t.text)
                    .font(bold_font()),
                Space::with_height(4),
                text("Select a screen region or import an image. Preview it locally, extract text and LaTeX with optional CPU OCR, edit, then send only the reviewed text to the model.")
                    .size(11)
                    .color(t.muted)
                    .align_x(Alignment::Center),
                Space::with_height(12),
                actions,
                Space::with_height(12),
                container(notes.width(Length::Fill))
                    .padding(9)
                    .width(Length::Fill)
                    .style(container_style(
                        Some(t.surface1),
                        Some(t.border),
                        9.0,
                    )),
            ]
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .max_width(480.0),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(14)
    .into()
}

fn document_view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let Some(doc) = &app.reader.selected else {
        return Space::with_height(0).into();
    };
    let record = &doc.record;
    let expanded = app.expanded_layout();
    let status_color = match record.status.as_str() {
        "ready" => t.success,
        "failed" => t.error,
        "sent" => t.blue,
        _ => t.muted,
    };

    let header = row![
        column![
            text("SELECTED PAGE")
                .size(8)
                .color(t.faint)
                .font(bold_font()),
            text(truncate(&record.source_label, 34))
                .size(12)
                .color(t.text)
                .font(bold_font()),
        ]
        .width(Length::Fill),
        crate::views::status_chip(record.status.clone(), status_color, t),
        Space::with_width(4),
        small_btn(
            "Save",
            ButtonKind::Secondary,
            t,
            (!app.reader.busy).then_some(Message::ReaderSave)
        ),
        icon_btn(
            "×",
            ButtonKind::Danger,
            t,
            Some(Message::RequestDeleteExtraction(record.id))
        ),
    ]
    .align_y(Alignment::Center)
    .spacing(4);

    let actions = row![
        tool_btn("▤", "Import", false, t, Some(Message::ReaderOpenFilePicker)),
        tool_btn(
            "⌖",
            "Capture",
            false,
            t,
            (!app.reader.busy
                && app
                    .reader
                    .capabilities
                    .as_ref()
                    .map(|s| s.capabilities.capture_supported)
                    .unwrap_or(false))
            .then_some(Message::ReaderCaptureScreen),
        ),
        tool_btn(
            "◎",
            if app.reader.busy {
                "OCR running"
            } else {
                "Run OCR"
            },
            app.reader.busy,
            t,
            (!app.reader.busy).then_some(Message::ReaderRunOcr),
        ),
        horizontal_space(),
        text(format!(
            "{}×{} · {}",
            record.width.unwrap_or(0),
            record.height.unwrap_or(0),
            if record.ocr_engine.is_empty() {
                "OCR not run".to_string()
            } else {
                format!(
                    "{}{}",
                    record.ocr_engine,
                    if record.ocr_version.is_some() {
                        ""
                    } else {
                        " · local CPU"
                    }
                )
            }
        ))
        .size(9)
        .color(t.faint),
    ]
    .align_y(Alignment::Center)
    .spacing(4)
    .width(Length::Fill);

    let preview = preview_panel(app, doc);

    let warnings: Element<'_, Message> = if record.warnings.is_empty() {
        Space::with_height(0).into()
    } else {
        let mut lines = column![].spacing(3);
        for warning in record.warnings.iter().take(3) {
            lines = lines.push(
                text(format!(
                    "▲ {}{}",
                    warning.message,
                    if warning.snippet.is_empty() {
                        String::new()
                    } else {
                        format!(" — “{}”", truncate(&warning.snippet, 48))
                    }
                ))
                .size(10)
                .color(t.text_soft),
            );
        }
        if record.warnings.len() > 3 {
            lines = lines.push(
                text(format!(
                    "+ {} more confidence warning(s)",
                    record.warnings.len() - 3
                ))
                .size(9)
                .color(t.muted),
            );
        }
        container(lines.width(Length::Fill))
            .padding(8)
            .width(Length::Fill)
            .style(container_style(Some(t.amber_dim), Some(t.amber), 8.0))
            .into()
    };

    let editor_panel = editor_panel(app, expanded);
    let send_panel = send_panel(app, expanded);

    let body: Element<'_, Message> = if expanded {
        row![
            column![preview, Space::with_height(8), warnings,]
                .width(Length::FillPortion(9))
                .spacing(0),
            Space::with_width(12),
            column![editor_panel, Space::with_height(8), send_panel,]
                .width(Length::FillPortion(11))
                .spacing(0),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        column![
            preview,
            if record.warnings.is_empty() {
                Space::with_height(0)
            } else {
                Space::with_height(6)
            },
            warnings,
            Space::with_height(8),
            editor_panel,
            Space::with_height(8),
            send_panel,
        ]
        .width(Length::Fill)
        .into()
    };

    let header_block = column![
        header,
        Space::with_height(6),
        actions,
        Space::with_height(8)
    ]
    .width(Length::Fill)
    .padding([8, 10]);

    if expanded {
        column![header_block, body]
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([0, 10])
            .into()
    } else {
        scrollable(
            column![header_block, body]
                .width(Length::Fill)
                .padding([0, 6]),
        )
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
    }
}

fn preview_panel<'a>(app: &'a App, doc: &'a crate::app::ReaderDocumentUi) -> Element<'a, Message> {
    let t = app.tokens();
    let expanded = app.expanded_layout();
    let zoom = doc.zoom;
    let zoom_row = row![
        icon_btn("−", ButtonKind::Secondary, t, Some(Message::ReaderZoomOut)),
        Space::with_width(4),
        text(format!("{:.0}%", zoom * 100.0))
            .size(10)
            .color(t.text_soft)
            .width(Length::Fixed(40.0)),
        icon_btn("+", ButtonKind::Secondary, t, Some(Message::ReaderZoomIn)),
        Space::with_width(4),
        small_btn("Fit", ButtonKind::Ghost, t, Some(Message::ReaderZoomReset)),
        horizontal_space(),
    ]
    .align_y(Alignment::Center)
    .spacing(0);

    let preview: Element<'_, Message> = match (&doc.preview_handle, doc.preview_size) {
        (Some(handle), Some((pw, ph))) => {
            let viewport_h = if expanded { 240.0 } else { 176.0 };
            let available_w = if expanded {
                340.0
            } else {
                (app.window_size.width - 56.0).max(200.0)
            };
            let fit = (available_w / pw.max(1) as f32)
                .min(viewport_h / ph.max(1) as f32)
                .max(0.02);
            let display_w = (pw as f32 * fit * zoom).max(40.0);
            let display_h = (ph as f32 * fit * zoom).max(30.0);
            let content_w = display_w.max(available_w);
            let content_h = display_h.max(viewport_h);
            let canvas = container(
                image(handle.clone())
                    .content_fit(ContentFit::Fill)
                    .width(Length::Fixed(display_w))
                    .height(Length::Fixed(display_h)),
            )
            .width(Length::Fixed(content_w))
            .height(Length::Fixed(content_h))
            .center_x(Length::Fixed(content_w))
            .center_y(Length::Fixed(content_h));
            container(
                scrollable(canvas)
                    .direction(scrollable::Direction::Both {
                        vertical: scrollable::Scrollbar::new().width(5),
                        horizontal: scrollable::Scrollbar::new().width(5),
                    })
                    .height(Length::Fixed(viewport_h))
                    .width(Length::Fill),
            )
            .padding(4)
            .width(Length::Fill)
            .style(container_style(Some(t.code_bg), Some(t.border), 9.0))
            .into()
        }
        _ => container(
            column![
                status_dot(t.amber, 6.0),
                Space::with_height(5),
                text("Preview unavailable — the local image file may have been removed.")
                    .size(10)
                    .color(t.muted),
            ]
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(80.0))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(container_style(Some(t.code_bg), Some(t.border), 9.0))
        .into(),
    };

    column![zoom_row, Space::with_height(4), preview]
        .width(Length::Fill)
        .into()
}

fn editor_panel(app: &App, expanded: bool) -> Element<'_, Message> {
    let t = app.tokens();
    let markdown = app.reader.editor.text();
    let tabs = row![
        small_btn(
            "Edit text",
            if app.reader.show_preview {
                ButtonKind::ChipIdle
            } else {
                ButtonKind::ChipActive
            },
            t,
            Some(Message::ReaderTogglePreview)
        ),
        small_btn(
            "Preview math",
            if app.reader.show_preview {
                ButtonKind::ChipActive
            } else {
                ButtonKind::ChipIdle
            },
            t,
            Some(Message::ReaderTogglePreview)
        ),
        Space::with_width(6),
        text("LaTeX: $...$ / $$...$$")
            .size(9)
            .color(t.faint)
            .width(Length::Fill),
    ]
    .align_y(Alignment::Center)
    .spacing(4);

    let height = if expanded { 200.0 } else { 168.0 };
    let body: Element<'_, Message> = if app.reader.show_preview {
        container(
            scrollable(
                container(if markdown.trim().is_empty() {
                    text("Nothing to preview yet. Run OCR or type extracted text in Edit text.")
                        .size(11)
                        .color(t.muted)
                        .into()
                } else {
                    reader_preview(&markdown, t)
                })
                .padding(9)
                .width(Length::Fill),
            )
            .height(Length::Fixed(height))
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .style(container_style(Some(t.code_bg), Some(t.border), 9.0))
        .into()
    } else {
        container(
            text_editor(&app.reader.editor)
                .placeholder("Run OCR or type/paste extracted text and LaTeX here…")
                .on_action(Message::ReaderEditorAction)
                .height(Length::Fixed(height))
                .padding(9)
                .size(12)
                .style(text_editor_style(t)),
        )
        .width(Length::Fill)
        .into()
    };

    let mut panel = column![tabs, Space::with_height(5), body].width(Length::Fill);
    if let Some(ocr) = app
        .reader
        .capabilities
        .as_ref()
        .map(|snapshot| &snapshot.capabilities.ocr)
    {
        if !ocr.available {
            panel = panel.push(Space::with_height(5));
            panel = panel.push(
                text(format!(
                    "OCR unavailable: {}. You can still edit manually.",
                    ocr.reason
                        .clone()
                        .unwrap_or_else(|| "no local engine found".into())
                ))
                .size(9)
                .color(t.amber),
            );
        }
    }
    panel.into()
}

fn send_panel(app: &App, expanded: bool) -> Element<'_, Message> {
    let t = app.tokens();
    let markdown = app.reader.editor.text();
    let can_send = !app.reader.busy && !app.streaming && !markdown.trim().is_empty();
    let columns = if expanded { 6 } else { 3 };
    let mut modes = column![].spacing(4).width(Length::Fill);
    for chunk in ReaderMode::ALL.chunks(columns) {
        let mut line = row![].spacing(4).width(Length::Fill);
        for mode in chunk {
            line = line.push(mode_button(app, *mode, t));
        }
        modes = modes.push(line);
    }
    let ask: Element<'_, Message> = if app.reader.mode == ReaderMode::Ask {
        row![
            crate::widgets::input("Ask a question about this page…", &app.reader.question, t)
                .on_input(Message::ReaderQuestionChanged)
                .on_submit(Message::ReaderSend),
        ]
        .into()
    } else {
        Space::with_height(0).into()
    };
    let _ = &app.reader.selected;
    container(
        column![
            text("STUDY ACTION")
                .size(8)
                .color(t.faint)
                .font(bold_font()),
            Space::with_height(5),
            modes,
            if app.reader.mode == ReaderMode::Ask {
                Space::with_height(5)
            } else {
                Space::with_height(0)
            },
            ask,
            Space::with_height(8),
            row![
                text("Only the text above is sent to the text-only model. The image stays local.")
                    .size(9)
                    .color(t.faint)
                    .width(Length::Fill),
                Space::with_width(6),
                btn(
                    "Send to model",
                    ButtonKind::Primary,
                    t,
                    can_send.then_some(Message::ReaderSend)
                ),
            ]
            .align_y(Alignment::Center),
        ]
        .width(Length::Fill)
        .padding(9),
    )
    .width(Length::Fill)
    .style(container_style(Some(t.surface1), Some(t.border), 10.0))
    .into()
}

fn mode_label(mode: ReaderMode) -> &'static str {
    match mode {
        ReaderMode::Notes => "Summarize",
        other => other.label(),
    }
}

fn mode_button(app: &App, mode: ReaderMode, t: Tokens) -> Element<'static, Message> {
    button(
        text(mode_label(mode))
            .size(10)
            .color(if app.reader.mode == mode {
                t.accent_soft
            } else {
                t.text_soft
            }),
    )
    .width(Length::FillPortion(1))
    .padding([5, 5])
    .style(crate::theme::button_style(
        t,
        if app.reader.mode == mode {
            ButtonKind::ChipActive
        } else {
            ButtonKind::ChipIdle
        },
    ))
    .on_press(Message::ReaderModeSelected(mode))
    .clip(true)
    .into()
}

fn saved_pages_view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let mut items = column![].spacing(4).width(Length::Fill);
    if app.reader.summaries.is_empty() {
        items = items.push(
            text("No saved pages yet. Capture or import a page, then Save.")
                .size(11)
                .color(t.muted),
        );
    } else {
        for summary in &app.reader.summaries {
            items = items.push(saved_page_item(app, summary));
        }
    }
    column![
        row![
            icon_btn("←", ButtonKind::Ghost, t, Some(Message::ReaderToggleSaved)),
            Space::with_width(4),
            text("Saved pages").size(13).color(t.text).font(bold_font()),
            horizontal_space(),
            text(format!("{} local", app.reader.summaries.len()))
                .size(10)
                .color(t.faint),
        ]
        .align_y(Alignment::Center)
        .padding([8, 10]),
        scrollable(column![items].padding([0, 10]))
            .height(Length::Fill)
            .width(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn saved_page_item(app: &App, summary: &ReaderSummary) -> Element<'static, Message> {
    let t = app.tokens();
    let selected = app
        .reader
        .selected
        .as_ref()
        .map(|doc| doc.record.id == summary.id)
        .unwrap_or(false);
    let status_color = match summary.status.as_str() {
        "ready" => t.success,
        "failed" => t.error,
        "sent" => t.blue,
        _ => t.muted,
    };
    let label = truncate(&summary.source_label, 36);
    let preview = if summary.preview.is_empty() {
        "No extracted text yet".to_string()
    } else {
        truncate(&summary.preview, 70)
    };
    let open = button(
        column![
            row![
                status_dot(status_color, 6.0),
                Space::with_width(5),
                text(label)
                    .size(11)
                    .color(if selected { t.accent_soft } else { t.text }),
            ]
            .align_y(Alignment::Center),
            text(preview).size(10).color(t.muted),
            row![
                text(summary.status.clone()).size(9).color(status_color),
                Space::with_width(6),
                text(summary.updated_at.clone()).size(9).color(t.faint),
                if summary.warning_count > 0 {
                    Space::with_width(6)
                } else {
                    Space::with_width(0)
                },
                if summary.warning_count > 0 {
                    text(format!("{} warning(s)", summary.warning_count))
                        .size(9)
                        .color(t.amber)
                } else {
                    text("").size(9)
                },
            ]
            .align_y(Alignment::Center),
        ]
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding([7, 8])
    .style(crate::theme::button_style(
        t,
        if selected {
            ButtonKind::NavActive
        } else {
            ButtonKind::Ghost
        },
    ))
    .on_press(Message::ReaderSelectSaved(summary.id));
    row![
        open,
        icon_btn(
            "×",
            ButtonKind::Ghost,
            t,
            Some(Message::RequestDeleteExtraction(summary.id))
        )
    ]
    .align_y(Alignment::Center)
    .spacing(2)
    .width(Length::Fill)
    .into()
}

fn truncate(value: &str, max_chars: usize) -> String {
    if value.chars().count() > max_chars {
        value
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect::<String>()
            + "…"
    } else {
        value.to_string()
    }
}

// Keep ReaderMode used in imports when Ask handling changes.
#[allow(dead_code)]
fn _anchor(_: ReaderMode, _: View) {}
