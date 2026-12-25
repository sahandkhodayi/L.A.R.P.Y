//! Reader workspace: capture/import → local preview → OCR → edit/preview → study modes.

use iced::widget::{column, container, image, row, scrollable, text, text_editor, Space};
use iced::{Alignment, ContentFit, Element, Length};

use larpy_core::models::ReaderMode;

use crate::app::{App, Message};
use crate::backend::ReaderSummary;
use crate::mascot::mascot;
use crate::theme::{container_style, ButtonKind, Tokens};
use crate::views::message::reader_preview;
use crate::views::view_shell;
use crate::widgets::{bold_font, btn, eyebrow, small_btn, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let snapshot = app.reader.capabilities.as_ref();
    let capture_available = snapshot
        .map(|snap| snap.capabilities.capture_supported)
        .unwrap_or(false);
    let has_selected = app.reader.selected.is_some();
    let actions = row![
        small_btn(
            "Import image",
            ButtonKind::Secondary,
            t,
            Some(Message::ReaderOpenFilePicker)
        ),
        small_btn(
            "Capture screen",
            ButtonKind::Secondary,
            t,
            (capture_available && !app.reader.busy).then_some(Message::ReaderCaptureScreen)
        ),
        small_btn(
            "Run OCR",
            ButtonKind::Secondary,
            t,
            (has_selected && !app.reader.busy).then_some(Message::ReaderRunOcr)
        ),
    ]
    .spacing(6)
    .into();

    let status_strip = reader_status_strip(app);
    let error_card: Element<'_, Message> = match &app.reader.error {
        Some(error) => container(
            row![
                status_dot(t.error, 7.0),
                Space::with_width(8),
                text(error.clone())
                    .size(12)
                    .color(t.text_soft)
                    .width(Length::Fill),
                small_btn(
                    "Dismiss",
                    ButtonKind::Ghost,
                    t,
                    Some(Message::DismissBanner)
                ),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(container_style(Some(t.error_dim), Some(t.error), 8.0))
        .into(),
        None => Space::with_height(0).into(),
    };
    let busy_card: Element<'_, Message> = if app.reader.busy {
        container(
            row![
                status_dot(t.blue, 7.0),
                Space::with_width(8),
                text(if app.reader.busy_label.is_empty() {
                    "Working…".to_string()
                } else {
                    app.reader.busy_label.clone()
                })
                .size(12)
                .color(t.text_soft),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(container_style(Some(t.blue_dim), Some(t.blue), 8.0))
        .into()
    } else {
        Space::with_height(0).into()
    };

    let saved_panel = saved_pages_panel(app);
    let document = document_panel(app);

    let main: Element<'_, Message> = if app.narrow {
        column![saved_pages_strip(app), Space::with_height(10), document,]
            .width(Length::Fill)
            .into()
    } else {
        row![
            container(saved_panel)
                .width(Length::Fixed(272.0))
                .height(Length::Fill)
                .style(container_style(Some(t.surface1), Some(t.border), 10.0))
                .padding(12),
            Space::with_width(12),
            container(document)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(container_style(Some(t.surface1), Some(t.border), 10.0))
                .padding(14),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };

    let content = column![
        status_strip,
        if app.reader.error.is_some() || app.reader.busy {
            Space::with_height(8)
        } else {
            Space::with_height(0)
        },
        error_card,
        if app.reader.error.is_some() {
            Space::with_height(6)
        } else {
            Space::with_height(0)
        },
        busy_card,
        if app.reader.error.is_some() || app.reader.busy {
            Space::with_height(6)
        } else {
            Space::with_height(0)
        },
        main,
    ]
    .padding([10, 18])
    .width(Length::Fill)
    .height(Length::Fill);

    view_shell(
        app,
        "Reader",
        "Local capture & OCR · explicit send to text model",
        actions,
        content.into(),
    )
}

fn ocr_summary(app: &App) -> (bool, String, Option<String>, Option<String>) {
    match app
        .reader
        .capabilities
        .as_ref()
        .map(|s| &s.capabilities.ocr)
    {
        Some(ocr) => {
            if ocr.available {
                (
                    true,
                    format!(
                        "OCR ready · {}{}",
                        ocr.engine,
                        ocr.version
                            .as_deref()
                            .map(|v| format!(" {v}"))
                            .unwrap_or_default()
                    ),
                    None,
                    None,
                )
            } else {
                (
                    false,
                    "OCR unavailable".into(),
                    ocr.reason.clone(),
                    ocr.install_hint.clone(),
                )
            }
        }
        None => (false, "Checking OCR…".into(), None, None),
    }
}

fn reader_status_strip(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let (ocr_available, ocr_label, ocr_reason, ocr_hint) = ocr_summary(app);
    let capture_note = app
        .reader
        .capabilities
        .as_ref()
        .map(|snap| snap.capabilities.capture_notes.join(" "))
        .unwrap_or_default();
    let mut strip = row![
        status_dot(if ocr_available { t.success } else { t.amber }, 7.0),
        Space::with_width(6),
        text(ocr_label)
            .size(11)
            .color(if ocr_available { t.text_soft } else { t.amber }),
        Space::with_width(12),
        status_dot(t.accent, 6.0),
        Space::with_width(6),
        text("Images never leave this device unless you send the extracted text.")
            .size(11)
            .color(t.muted),
    ]
    .align_y(Alignment::Center);
    if let Some(reason) = ocr_reason {
        strip = strip
            .push(Space::with_width(8))
            .push(text(reason).size(10).color(t.faint).width(Length::Fill));
    }
    let mut wrapper = column![strip.width(Length::Fill)].spacing(2);
    if let Some(hint) = ocr_hint {
        wrapper = wrapper.push(text(hint).size(10).color(t.faint));
    }
    if !capture_note.trim().is_empty() && !app.narrow {
        wrapper = wrapper.push(
            text(format!("Capture: {capture_note}"))
                .size(10)
                .color(t.faint),
        );
    }
    container(wrapper)
        .padding([7, 10])
        .width(Length::Fill)
        .style(container_style(Some(t.surface0), Some(t.border), 8.0))
        .into()
}

fn saved_pages_strip(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let mut rows = column![].spacing(4);
    if app.reader.summaries.is_empty() {
        rows = rows.push(text("No saved pages yet.").size(11).color(t.muted));
    } else {
        for summary in app.reader.summaries.iter().take(8) {
            rows = rows.push(reader_summary_item(app, summary));
        }
    }
    container(
        column![
            text("Saved pages").size(10).color(t.muted),
            Space::with_height(4),
            scrollable(rows).height(Length::Fixed(96.0)),
        ]
        .width(Length::Fill),
    )
    .padding(10)
    .width(Length::Fill)
    .style(container_style(Some(t.surface1), Some(t.border), 9.0))
    .into()
}

fn saved_pages_panel(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let mut items = column![].spacing(6).width(Length::Fill);
    if app.reader.summaries.is_empty() {
        items = items.push(
            text("Saved pages appear here. Import an image or capture a screen, run OCR, then save the page locally.")
                .size(12)
                .color(t.muted),
        );
    } else {
        for summary in &app.reader.summaries {
            items = items.push(reader_summary_item(app, summary));
        }
    }
    column![
        text("Saved pages").size(13).color(t.text).font(bold_font()),
        Space::with_height(4),
        text(format!(
            "{} page(s) stored locally",
            app.reader.summaries.len()
        ))
        .size(10)
        .color(t.muted),
        Space::with_height(8),
        scrollable(items).height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn reader_summary_item(app: &App, summary: &ReaderSummary) -> Element<'static, Message> {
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
    let label = if summary.source_label.chars().count() > 34 {
        summary.source_label.chars().take(33).collect::<String>() + "…"
    } else {
        summary.source_label.clone()
    };
    let preview = if summary.preview.chars().count() > 70 {
        summary.preview.chars().take(69).collect::<String>() + "…"
    } else if summary.preview.is_empty() {
        "No extracted text yet".to_string()
    } else {
        summary.preview.clone()
    };
    let open = iced::widget::button(
        column![
            row![
                status_dot(status_color, 6.0),
                Space::with_width(5),
                text(label)
                    .size(12)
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
        small_btn(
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

fn document_panel(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let Some(doc) = &app.reader.selected else {
        return empty_reader_state(app);
    };
    let record = &doc.record;
    let status_color = match record.status.as_str() {
        "ready" => t.success,
        "failed" => t.error,
        "sent" => t.blue,
        _ => t.muted,
    };
    let header = row![
        column![
            eyebrow("PAGE", t),
            text(record.source_label.clone())
                .size(15)
                .color(t.text)
                .font(bold_font()),
        ]
        .width(Length::Fill),
        crate::views::status_chip(record.status.clone(), status_color, t),
        Space::with_width(6),
        small_btn(
            "Save page",
            ButtonKind::Secondary,
            t,
            (!app.reader.busy).then_some(Message::ReaderSave)
        ),
        small_btn(
            "Delete",
            ButtonKind::Danger,
            t,
            Some(Message::RequestDeleteExtraction(record.id))
        ),
    ]
    .align_y(Alignment::Center);

    let preview: Element<'_, Message> = match &doc.preview_handle {
        Some(handle) => container(
            image(handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(210.0))
        .padding(8)
        .style(container_style(Some(t.code_bg), Some(t.border), 8.0))
        .into(),
        None => container(
            text("Preview unavailable — the local image file may have been removed.")
                .size(12)
                .color(t.muted),
        )
        .width(Length::Fill)
        .height(Length::Fixed(90.0))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(container_style(Some(t.code_bg), Some(t.border), 8.0))
        .into(),
    };

    let metadata = format!(
        "Local image preview{} · {}×{} · OCR: {}{}{} · Review OCR before sending; extracted text is treated as untrusted reference.",
        if record.image_path.is_some() { " (saved)" } else { "" },
        record.width.unwrap_or(0),
        record.height.unwrap_or(0),
        if record.ocr_engine.is_empty() { "not run" } else { &record.ocr_engine },
        record
            .ocr_version
            .as_deref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default(),
        if record.ocr_engine.is_empty() { "" } else { " · local CPU" }
    );

    let warnings: Element<'_, Message> = if record.warnings.is_empty() {
        Space::with_height(0).into()
    } else {
        let mut warning_lines = column![].spacing(4);
        for warning in record.warnings.iter().take(4) {
            warning_lines = warning_lines.push(
                row![
                    text("▲").size(10).color(t.amber),
                    Space::with_width(6),
                    text(format!(
                        "{}{}",
                        warning.message,
                        if warning.snippet.is_empty() {
                            String::new()
                        } else {
                            format!(" — “{}”", warning.snippet)
                        }
                    ))
                    .size(11)
                    .color(t.text_soft)
                    .width(Length::Fill),
                ]
                .align_y(Alignment::Start),
            );
        }
        if record.warnings.len() > 4 {
            warning_lines = warning_lines.push(
                text(format!("+ {} more warnings", record.warnings.len() - 4))
                    .size(10)
                    .color(t.muted),
            );
        }
        container(
            column![
                text(format!("OCR warnings ({})", record.warnings.len()))
                    .size(11)
                    .color(t.amber)
                    .font(bold_font()),
                Space::with_height(4),
                warning_lines,
            ]
            .width(Length::Fill),
        )
        .padding(10)
        .width(Length::Fill)
        .style(container_style(Some(t.amber_dim), Some(t.amber), 8.0))
        .into()
    };

    let markdown = app.reader.editor.text();
    let text_panel: Element<'_, Message> = column![
        row![
            small_btn(
                "Edit",
                if app.reader.show_preview {
                    ButtonKind::ChipIdle
                } else {
                    ButtonKind::ChipActive
                },
                t,
                Some(Message::ReaderTogglePreview)
            ),
            small_btn(
                "Rendered preview",
                if app.reader.show_preview {
                    ButtonKind::ChipActive
                } else {
                    ButtonKind::ChipIdle
                },
                t,
                Some(Message::ReaderTogglePreview)
            ),
            Space::with_width(8),
            text("Preserve $...$ / $$...$$ LaTeX. Native preview typesets common LaTeX; it is not a full TeX engine.")
                .size(10)
                .color(t.faint)
                .width(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
        Space::with_height(6),
        if app.reader.show_preview {
            container(
                scrollable(
                    container(if markdown.trim().is_empty() {
                        text("Nothing to preview yet. Run OCR or write extracted text in Edit.")
                            .size(12)
                            .color(t.muted)
                            .into()
                    } else {
                        reader_preview(&markdown, t)
                    })
                    .padding(12)
                    .width(Length::Fill),
                )
                .height(Length::Fixed(210.0)),
            )
            .width(Length::Fill)
            .style(container_style(Some(t.code_bg), Some(t.border), 8.0))
        } else {
            container(
                text_editor(&app.reader.editor)
                    .placeholder("Run OCR or type/paste extracted text and LaTeX here…")
                    .on_action(Message::ReaderEditorAction)
                    .height(Length::Fixed(210.0))
                    .padding(12)
                    .size(13),
            )
            .width(Length::Fill)
            .style(container_style(Some(t.code_bg), Some(t.border), 8.0))
        },
    ]
    .width(Length::Fill)
    .into();

    let mode_buttons = study_modes(app);

    let ask_row: Element<'_, Message> = if app.reader.mode == ReaderMode::Ask {
        row![
            crate::widgets::input("Ask a question about this page…", &app.reader.question, t)
                .on_input(Message::ReaderQuestionChanged)
                .on_submit(Message::ReaderSend),
            Space::with_width(8),
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        Space::with_height(0).into()
    };

    let send_panel = container(
        column![
            mode_buttons,
            if app.reader.mode == ReaderMode::Ask {
                Space::with_height(8)
            } else {
                Space::with_height(0)
            },
            ask_row,
            if app.reader.mode == ReaderMode::Ask {
                Space::with_height(8)
            } else {
                Space::with_height(0)
            },
            row![
                text("Text-only route: only the reviewed extracted text/LaTeX (and your question) is sent to the configured cloud model — never the image.")
                    .size(10)
                    .color(t.faint)
                    .width(Length::Fill),
                Space::with_width(8),
                btn(
                    "Send to model",
                    ButtonKind::Primary,
                    t,
                    (!app.reader.busy && !app.streaming).then_some(Message::ReaderSend)
                ),
            ]
            .align_y(Alignment::Center),
        ]
        .width(Length::Fill)
        .padding(12),
    )
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 9.0));

    scrollable(
        column![
            header,
            Space::with_height(8),
            preview,
            Space::with_height(6),
            text(metadata).size(10).color(t.muted),
            if record.warnings.is_empty() {
                Space::with_height(0)
            } else {
                Space::with_height(8)
            },
            warnings,
            Space::with_height(10),
            text_panel,
            Space::with_height(10),
            send_panel,
        ]
        .width(Length::Fill),
    )
    .height(Length::Fill)
    .width(Length::Fill)
    .into()
}

fn study_modes(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    if app.narrow {
        let mut rows = column![].spacing(5);
        for chunk in ReaderMode::ALL.chunks(3) {
            let mut line = row![].spacing(5);
            for mode in chunk {
                line = line.push(mode_button(app, *mode, t));
            }
            rows = rows.push(line);
        }
        rows.into()
    } else {
        let mut line = row![].spacing(5);
        for mode in ReaderMode::ALL {
            line = line.push(mode_button(app, mode, t));
        }
        line.into()
    }
}

fn mode_button(app: &App, mode: ReaderMode, t: Tokens) -> Element<'static, Message> {
    small_btn(
        mode.label(),
        if app.reader.mode == mode {
            ButtonKind::ChipActive
        } else {
            ButtonKind::ChipIdle
        },
        t,
        Some(Message::ReaderModeSelected(mode)),
    )
}

fn empty_reader_state(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let capabilities = app.reader.capabilities.as_ref();
    let capture_available = capabilities
        .map(|snap| snap.capabilities.capture_supported)
        .unwrap_or(false);
    let (_, _, ocr_reason, ocr_hint) = ocr_summary(app);
    let mut buttons = row![btn(
        "Import image",
        ButtonKind::Primary,
        t,
        Some(Message::ReaderOpenFilePicker)
    ),]
    .spacing(8);
    if capture_available {
        buttons = buttons.push(btn(
            "Capture screen",
            ButtonKind::Secondary,
            t,
            Some(Message::ReaderCaptureScreen),
        ));
    }
    let mut notes = column![].spacing(4);
    if let Some(reason) = ocr_reason {
        notes = notes.push(text(format!("OCR: {reason}")).size(11).color(t.muted));
    }
    if let Some(hint) = ocr_hint {
        notes = notes.push(text(hint).size(11).color(t.faint));
    }
    if let Some(snap) = capabilities {
        for note in snap.capabilities.capture_notes.iter().take(2) {
            notes = notes.push(text(format!("Capture: {note}")).size(11).color(t.faint));
        }
    }
    container(
        column![
            mascot(
                larpy_core::state::AssistantState::Working,
                app.animation_phase,
                app.reduced_motion(),
                t,
                130.0
            ),
            Space::with_height(6),
            text("Read a page locally")
                .size(20)
                .color(t.text)
                .font(bold_font()),
            Space::with_height(6),
            text("Import an image, capture the screen where supported, or drop an image anywhere in the window. Preview it locally, extract text and math with optional local CPU OCR, edit, save, then send selected text to the text-only model in a study mode.")
                .size(12)
                .color(t.muted),
            Space::with_height(14),
            buttons,
            Space::with_height(12),
            notes,
            Space::with_height(10),
            text("Saved pages, warnings and extracted LaTeX live in local SQLite; images live in the private captures folder.")
                .size(10)
                .color(t.faint),
        ]
        .align_x(Alignment::Center)
        .max_width(560),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .padding(18)
    .into()
}
