//! Home / command center view.

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use crate::app::{App, Message, View};
use crate::backend::ReaderSummary;
use crate::views::{connection_color, status_chip, view_shell};
use crate::widgets::{
    badge, bold_font, btn, card, divider, eyebrow, hint_row, input, small_btn, status_dot,
};
use larpy_core::events::EngineStatus;
use larpy_core::models::ReaderMode;

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let actions = row![
        btn(
            "Open Reader",
            crate::theme::ButtonKind::Secondary,
            t,
            Some(Message::Navigate(View::Reader))
        ),
        btn(
            "Settings",
            crate::theme::ButtonKind::Ghost,
            t,
            Some(Message::Navigate(View::Settings))
        ),
    ]
    .spacing(6)
    .into();

    let hero_left = column![
        eyebrow("COMMAND CENTER", t),
        Space::with_height(4),
        text("Your personal AI workstation")
            .size(26)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(6),
        text("Chat with cloud intelligence, read pages with local OCR, and study with a companion that lives on your desktop. Files, history and captures stay local unless you explicitly send them.")
            .size(13)
            .color(t.text_soft),
        Space::with_height(16),
        row![
            input(
                "Ask L.A.R.P.Y. anything, or paste a page question…",
                &app.composer,
                t
            )
            .on_input(Message::ComposerChanged)
            .on_submit(Message::HomeSubmit),
            Space::with_width(8),
            btn(
                "Start",
                crate::theme::ButtonKind::Primary,
                t,
                Some(Message::HomeSubmit)
            ),
        ]
        .align_y(Alignment::Center),
        Space::with_height(12),
        row![
            small_btn(
                "+ New chat",
                crate::theme::ButtonKind::Secondary,
                t,
                Some(Message::NewChat)
            ),
            small_btn(
                "Reader",
                crate::theme::ButtonKind::Secondary,
                t,
                Some(Message::Navigate(View::Reader))
            ),
            small_btn(
                "Voice settings",
                crate::theme::ButtonKind::Ghost,
                t,
                Some(Message::Navigate(View::Settings))
            ),
        ]
        .spacing(6),
        Space::with_height(14),
        row![
            status_chip(
                app.connection_status.short_label(),
                connection_color(app),
                t
            ),
            badge(
                if app.model.is_empty() {
                    "No model".to_string()
                } else {
                    app.model.clone()
                },
                t.text_soft,
                t.surface2,
                t.border,
                t
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .width(Length::Fill);

    let state = app.assistant_state;
    let hero_right = column![
        crate::mascot::mascot(state, app.animation_phase, app.reduced_motion(), t, 190.0),
        Space::with_height(2),
        container(text(state.label()).size(12).color(t.text).font(bold_font()))
            .padding([3, 10])
            .style(crate::theme::container_style(
                Some(t.surface2),
                Some(t.border),
                9.0
            )),
        Space::with_height(6),
        container(text(state.description()).size(11).color(t.muted),)
            .max_width(230.0)
            .center_x(Length::Fixed(232.0)),
    ]
    .align_x(Alignment::Center)
    .width(Length::Fixed(240.0));

    let hero: Element<'_, Message> = container(
        row![hero_left, Space::with_width(14), hero_right]
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(20)
    .width(Length::Fill)
    .style(crate::theme::container_style(
        Some(t.surface1),
        Some(t.border),
        12.0,
    ))
    .into();

    let recent = recent_card(app);
    let provider = provider_card(app);
    let voice = voice_card(app);
    let reader = reader_card(app);

    let body: Element<'_, Message> = if app.narrow {
        column![
            recent,
            Space::with_height(12),
            provider,
            Space::with_height(12),
            reader,
            Space::with_height(12),
            voice
        ]
        .spacing(0)
        .into()
    } else {
        row![
            column![recent, Space::with_height(12), voice].width(Length::FillPortion(1)),
            Space::with_width(12),
            column![provider, Space::with_height(12), reader].width(Length::FillPortion(1)),
        ]
        .width(Length::Fill)
        .into()
    };

    let content = scrollable(
        column![hero, Space::with_height(14), body]
            .width(Length::Fill)
            .padding([16, 18]),
    )
    .height(Length::Fill)
    .width(Length::Fill);

    view_shell(
        app,
        "Home",
        "Command center · local-first desktop companion",
        actions,
        content.into(),
    )
}

fn recent_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let mut list = column![].spacing(6);
    if app.conversations.is_empty() {
        list = list.push(
            text("No saved conversations yet. Start from the command bar above or open Reader to study a page.")
                .size(12)
                .color(t.muted),
        );
    } else {
        for summary in app.conversations.iter().take(5) {
            let title = if summary.conversation.title.chars().count() > 44 {
                summary
                    .conversation
                    .title
                    .chars()
                    .take(43)
                    .collect::<String>()
                    + "…"
            } else {
                summary.conversation.title.clone()
            };
            list = list.push(
                row![
                    small_btn(
                        title,
                        crate::theme::ButtonKind::Ghost,
                        t,
                        Some(Message::SelectConversation(summary.conversation.id))
                    ),
                    Space::with_width(6),
                    text(format!(
                        "{} msg · {}",
                        summary.message_count,
                        crate::app::format_timestamp(summary.conversation.updated_at)
                    ))
                    .size(10)
                    .color(t.muted),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
            );
        }
    }
    card(
        column![
            row![
                text("Recent conversations")
                    .size(13)
                    .color(t.text)
                    .font(bold_font()),
                iced::widget::horizontal_space(),
                small_btn(
                    "View all",
                    crate::theme::ButtonKind::Ghost,
                    t,
                    Some(Message::Navigate(View::Chat))
                ),
            ]
            .align_y(Alignment::Center),
            Space::with_height(8),
            list,
        ]
        .width(Length::Fill),
        t,
    )
}

fn provider_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let settings = app.settings_view.as_ref();
    let base_url = settings
        .map(|view| view.base_url.clone())
        .unwrap_or_else(|| app.form_base_url.clone());
    let credential = if app.credentials_configured() {
        format!("Configured · {}", app.credential_source())
    } else {
        "Not configured".to_string()
    };
    let ocr = app
        .reader
        .capabilities
        .as_ref()
        .map(|snapshot| &snapshot.capabilities.ocr);
    let ocr_text = match ocr {
        Some(ocr) if ocr.available => format!(
            "{} {}{}",
            ocr.engine,
            ocr.version.as_deref().unwrap_or(""),
            if ocr.version.is_some() { "" } else { "ready" }
        ),
        Some(ocr) => ocr.reason.clone().unwrap_or_else(|| "Unavailable".into()),
        None => "Checking…".into(),
    };
    let platform = app
        .platform
        .as_ref()
        .map(|info| {
            format!(
                "{} · {} display",
                info.environment_label, info.display_server
            )
        })
        .unwrap_or_else(|| "Unknown".into());
    let mut notes = column![].spacing(4);
    if let Some(platform_info) = &app.platform {
        for note in platform_info.notes.iter().take(3) {
            notes = notes.push(text(format!("• {note}")).size(11).color(t.muted));
        }
    }
    if let Some(ocr) = ocr {
        if !ocr.available {
            if let Some(reason) = &ocr.reason {
                notes = notes.push(text(format!("• {reason}")).size(11).color(t.muted));
            }
            if let Some(hint) = &ocr.install_hint {
                notes = notes.push(text(format!("• {hint}")).size(11).color(t.muted));
            }
        }
    }
    card(
        column![
            text("Provider & system")
                .size(13)
                .color(t.text)
                .font(bold_font()),
            Space::with_height(8),
            hint_row("Provider", "openai_compatible", t),
            hint_row("Model", app.model.clone(), t),
            hint_row("Endpoint", base_url, t),
            hint_row("Credentials", credential, t),
            hint_row("Connection", app.connection_status.short_label(), t),
            hint_row("Local OCR", ocr_text, t),
            hint_row("Environment", platform, t),
            hint_row(
                "Database",
                settings.map(|v| v.db_path.clone()).unwrap_or_default(),
                t
            ),
            if app
                .reader
                .capabilities
                .as_ref()
                .map(|s| !s.capabilities.capture_notes.is_empty())
                .unwrap_or(false)
            {
                Space::with_height(4)
            } else {
                Space::with_height(0)
            },
            notes,
        ]
        .width(Length::Fill),
        t,
    )
}

fn reader_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let snapshot = app.reader.capabilities.as_ref();
    let capture_available = snapshot
        .map(|snap| snap.capabilities.capture_supported)
        .unwrap_or(false);
    let capture_text = if capture_available {
        snapshot
            .map(|snap| snap.capabilities.capture_methods.join(", "))
            .unwrap_or_default()
    } else {
        "Unavailable in this environment (image import always works)".into()
    };
    let modes = ReaderMode::ALL
        .iter()
        .map(|mode| mode.label())
        .collect::<Vec<_>>()
        .join(" · ");
    let latest: Vec<&ReaderSummary> = app.reader.summaries.iter().take(3).collect();
    let mut latest_col = column![].spacing(4);
    for item in &latest {
        latest_col = latest_col.push(
            row![
                status_dot(
                    if item.status == "ready" {
                        t.success
                    } else if item.status == "failed" {
                        t.error
                    } else {
                        t.muted
                    },
                    6.0
                ),
                Space::with_width(6),
                text(format!(
                    "{} — {}",
                    item.source_label,
                    item.preview.chars().take(52).collect::<String>()
                ))
                .size(11)
                .color(t.text_soft)
                .width(Length::Fill),
            ]
            .align_y(Alignment::Center),
        );
    }
    if latest.is_empty() {
        latest_col = latest_col.push(text("No saved pages yet.").size(12).color(t.muted));
    }
    card(
        column![
            row![
                text("Reader").size(13).color(t.text).font(bold_font()),
                iced::widget::horizontal_space(),
                small_btn(
                    "Open",
                    crate::theme::ButtonKind::Secondary,
                    t,
                    Some(Message::Navigate(View::Reader))
                ),
            ]
            .align_y(Alignment::Center),
            Space::with_height(8),
            hint_row("Screen capture", capture_text, t),
            hint_row("Study modes", modes, t),
            Space::with_height(8),
            divider(t),
            Space::with_height(8),
            latest_col,
        ]
        .width(Length::Fill),
        t,
    )
}

fn engine_row<'a>(
    label: &'a str,
    status: &EngineStatus,
    t: crate::theme::Tokens,
) -> Element<'a, Message> {
    let detail = if status.available {
        status.engine.clone().unwrap_or_else(|| "Available".into())
    } else {
        status
            .reason
            .clone()
            .unwrap_or_else(|| "Unavailable".into())
    };
    column![
        row![
            status_dot(if status.available { t.success } else { t.amber }, 6.0),
            Space::with_width(6),
            text(label.to_string())
                .size(11)
                .color(t.muted)
                .width(Length::Fixed(96.0)),
            text(detail).size(11).color(t.text_soft).width(Length::Fill),
        ]
        .align_y(Alignment::Center),
        hint_element(status, t),
    ]
    .spacing(2)
    .into()
}

fn hint_element<'a>(status: &EngineStatus, t: crate::theme::Tokens) -> Element<'a, Message> {
    if !status.available
        && status
            .install_hint
            .as_deref()
            .map(|h| !h.is_empty())
            .unwrap_or(false)
    {
        text(format!(
            "  {}",
            status.install_hint.clone().unwrap_or_default()
        ))
        .size(10)
        .color(t.faint)
        .into()
    } else {
        Space::with_height(0).into()
    }
}

fn voice_card(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let status = app.voice_status.as_ref();
    let mut content = column![
        row![
            text("Voice").size(13).color(t.text).font(bold_font()),
            iced::widget::horizontal_space(),
            small_btn(
                "Settings",
                crate::theme::ButtonKind::Ghost,
                t,
                Some(Message::Navigate(View::Settings))
            ),
        ]
        .align_y(Alignment::Center),
        Space::with_height(8),
    ]
    .spacing(4);
    if let Some(status) = status {
        content = content
            .push(engine_row("Microphone", &status.recorder, t))
            .push(engine_row("Speech → text", &status.recognition, t))
            .push(engine_row("Text → speech", &status.synthesis, t));
    }
    content = content.push(Space::with_height(6)).push(
        text(if app.preferences.voice_consent {
            "Microphone consent granted. Push-to-talk records only while held or toggled; audio stays local for transcription and only the transcript goes to the text model."
        } else {
            "Push-to-talk will ask for microphone consent first. No always-listening microphone; audio is never uploaded."
        })
        .size(11)
        .color(t.muted),
    );
    card(content.width(Length::Fill), t)
}
