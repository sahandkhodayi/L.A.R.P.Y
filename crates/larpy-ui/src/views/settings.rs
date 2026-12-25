//! Compact settings panel: provider, diagnostics, appearance, hotkeys, voice.

use iced::widget::{column, container, row, scrollable, slider, text, toggler, Space};
use iced::{Alignment, Element, Length};

use crate::app::{App, ConnectionStatus, Message, View};
use crate::theme::{container_style, ButtonKind, ThemePreset, Tokens};
use crate::views::{connection_color, status_chip};
use crate::widgets::{badge, bold_font, btn, hint_row, icon_btn, input, small_btn, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let content = scrollable(
        container(
            column![
                row![
                    icon_btn(
                        "←",
                        ButtonKind::Ghost,
                        t,
                        Some(Message::Navigate(View::Companion))
                    ),
                    Space::with_width(4),
                    text("Settings").size(14).color(t.text).font(bold_font()),
                    iced::widget::horizontal_space(),
                    small_btn(
                        "Save preferences",
                        ButtonKind::Secondary,
                        t,
                        Some(Message::SavePreferences)
                    ),
                ]
                .align_y(Alignment::Center),
                Space::with_height(10),
                connection_section(app, t),
                Space::with_height(8),
                models_section(app, t),
                Space::with_height(8),
                appearance_section(app, t),
                Space::with_height(8),
                voice_section(app, t),
                Space::with_height(8),
                privacy_section(app, t),
                Space::with_height(8),
                diagnostics_section(app, t),
                Space::with_height(6),
            ]
            .width(Length::Fill)
            .max_width(600.0),
        )
        .width(Length::Fill)
        .center_x(Length::Fill)
        .padding([8, 10]),
    )
    .height(Length::Fill)
    .width(Length::Fill);

    content.into()
}

fn section<'a>(
    title: &'a str,
    subtitle: &'a str,
    body: impl Into<Element<'a, Message>>,
    t: Tokens,
) -> Element<'a, Message> {
    container(
        column![
            row![
                text(title).size(12).color(t.text).font(bold_font()),
                Space::with_width(6),
                text(subtitle).size(9).color(t.faint),
            ]
            .align_y(Alignment::Center),
            Space::with_height(7),
            body.into(),
        ]
        .width(Length::Fill),
    )
    .padding(10)
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 10.0))
    .into()
}

fn connection_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let endpoint = input("https://api.tokenrouter.com/v1", &app.form_base_url, t)
        .on_input(Message::BaseUrlChanged);
    let model_input = input("provider/model-id", &app.form_model, t)
        .on_input(Message::ModelChanged)
        .on_submit(Message::SaveProvider);
    let key_input = input("Paste API key (never shown again)", &app.api_key_input, t)
        .secure(true)
        .on_input(Message::ApiKeyChanged)
        .on_submit(Message::SaveApiKey);

    let status_color = connection_color(app);
    let status_title = app.connection_status.short_label();
    let status_detail = app.connection_status.detail();
    let credential = if app.credentials_configured() {
        format!("Stored · {}", app.credential_source())
    } else {
        "No API key configured".to_string()
    };

    let mut body = column![
        row![
            status_dot(status_color, 7.0),
            Space::with_width(6),
            status_chip(status_title, status_color, t),
        ]
        .align_y(Alignment::Center),
        Space::with_height(5),
        text(status_detail).size(10).color(t.text_soft),
    ]
    .width(Length::Fill);

    if let ConnectionStatus::Failed {
        category,
        message,
        retry_after,
    } = &app.connection_status
    {
        body = body.push(Space::with_height(5));
        body = body.push(
            container(
                text(format!(
                    "{} · {}{}",
                    crate::app::category_label(category),
                    message,
                    retry_after
                        .map(|s| format!(" Retry after {s:.1}s."))
                        .unwrap_or_default()
                ))
                .size(10)
                .color(t.text_soft),
            )
            .padding(7)
            .width(Length::Fill)
            .style(container_style(Some(t.error_dim), Some(t.error), 8.0)),
        );
    }

    body = body.push(Space::with_height(8));
    body = body.push(
        row![
            btn(
                "Test connection",
                ButtonKind::Primary,
                t,
                (!app.testing_connection && !app.streaming).then_some(Message::TestConnection)
            ),
            btn(
                "Save provider",
                ButtonKind::Secondary,
                t,
                (!app.streaming).then_some(Message::SaveProvider)
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    );
    body = body
        .push(Space::with_height(8))
        .push(text("Base URL").size(10).color(t.muted))
        .push(Space::with_height(3))
        .push(endpoint)
        .push(Space::with_height(7))
        .push(text("Model identifier").size(10).color(t.muted))
        .push(Space::with_height(3))
        .push(model_input)
        .push(Space::with_height(3))
        .push(
            text("Default route is text-only: Reader sends reviewed OCR text/LaTeX, never raw images.")
                .size(9)
                .color(t.faint),
        )
        .push(Space::with_height(8))
        .push(text("API key").size(10).color(t.muted))
        .push(Space::with_height(3))
        .push(
            row![
                key_input,
                Space::with_width(5),
                btn(
                    "Save key",
                    ButtonKind::Secondary,
                    t,
                    (!app.api_key_input.trim().is_empty()).then_some(Message::SaveApiKey)
                ),
            ]
            .align_y(Alignment::Center),
        )
        .push(Space::with_height(4))
        .push(
            text("Keys come from LARPY_API_KEY or the OS credential manager; never shown in logs or SQLite.")
                .size(9)
                .color(t.faint),
        )
        .push(Space::with_height(6))
        .push(hint_row("Credential status", credential, t));

    section(
        "Connection & model",
        "TokenRouter / OpenAI-compatible",
        body,
        t,
    )
}

fn models_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let mut list = column![].spacing(4).width(Length::Fill);
    if app.discovering_models {
        list = list.push(text("Loading models from /models…").size(10).color(t.blue));
    } else if let Some(error) = &app.discovery_error {
        list = list.push(
            container(text(error.clone()).size(10).color(t.text_soft))
                .padding(7)
                .width(Length::Fill)
                .style(container_style(Some(t.error_dim), Some(t.error), 7.0)),
        );
    } else if app.discovered_models.is_empty() {
        list = list.push(
            text("Discovery validates /models with your key but does not verify chat completions.")
                .size(10)
                .color(t.muted),
        );
    } else {
        list = list.push(
            text(format!(
                "{} models returned — pick one, then Test connection.",
                app.discovered_models.len()
            ))
            .size(10)
            .color(t.muted),
        );
        let mut grid = column![].spacing(3).width(Length::Fill);
        for model in app.discovered_models.iter().take(60) {
            grid = grid.push(small_btn(
                model.clone(),
                if app.form_model == *model {
                    ButtonKind::ChipActive
                } else {
                    ButtonKind::ChipIdle
                },
                t,
                Some(Message::SelectModel(model.clone())),
            ));
        }
        list = list.push(
            container(scrollable(grid).height(Length::Fixed(130.0)))
                .width(Length::Fill)
                .padding(7)
                .style(container_style(Some(t.surface2), Some(t.border), 8.0)),
        );
    }

    let body = column![
        btn(
            "Discover models",
            ButtonKind::Secondary,
            t,
            (!app.discovering_models && !app.streaming).then_some(Message::DiscoverModels)
        ),
        Space::with_height(7),
        list,
    ]
    .width(Length::Fill);

    section("Model discovery", "GET /models", body, t)
}

fn appearance_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let mut themes = row![].spacing(5).align_y(Alignment::Center);
    for preset in ThemePreset::ALL {
        themes = themes.push(small_btn(
            preset.label(),
            if app.preset() == preset {
                ButtonKind::ChipActive
            } else {
                ButtonKind::ChipIdle
            },
            t,
            Some(Message::ThemeSelected(preset)),
        ));
    }
    let hotkey_state = if app.hotkeys.is_active() {
        "Global shortcuts active".to_string()
    } else {
        "In-app shortcuts only on this platform".to_string()
    };
    let mut body = column![
        text("Theme").size(10).color(t.muted),
        Space::with_height(4),
        themes,
        Space::with_height(8),
        toggler(app.preferences.reduced_motion)
            .label("Reduce motion")
            .text_size(11)
            .on_toggle(Message::ReducedMotionToggled),
        toggler(app.preferences.on_top)
            .label("Always on top")
            .text_size(11)
            .on_toggle(Message::AlwaysOnTopToggled),
        Space::with_height(7),
        hint_row(
            "Window",
            format!(
                "{} × {} ({})",
                app.preferences.width,
                app.preferences.height,
                if app.preferences.compact {
                    "compact"
                } else {
                    "expanded"
                }
            ),
            t
        ),
        hint_row("Global hotkeys", hotkey_state, t),
        hint_row(
            "Show / hide",
            app.settings_view
                .as_ref()
                .map(|view| view.hotkey.clone())
                .unwrap_or_else(|| "Ctrl+Shift+Space".into()),
            t
        ),
        hint_row("Quick capture", "Ctrl+Shift+S", t),
        hint_row("Push-to-talk (in-app)", "Ctrl+Shift+V", t),
        Space::with_height(7),
        btn(
            if app.preferences.compact {
                "Expand window"
            } else {
                "Compact window"
            },
            ButtonKind::Secondary,
            t,
            Some(Message::ToggleExpanded),
        ),
    ]
    .width(Length::Fill);

    for warning in app.hotkeys.warnings() {
        body = body.push(Space::with_height(5));
        body = body.push(text(format!("• {warning}")).size(9).color(t.faint));
    }

    section("Appearance & window", "Theme, hotkeys, placement", body, t)
}

fn voice_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let consent_text = if app.preferences.voice_consent {
        "Consent granted · mic records only while push-to-talk is active"
    } else {
        "Consent not granted · microphone stays off"
    };
    let consent_chip = status_chip(
        consent_text,
        if app.preferences.voice_consent {
            t.success
        } else {
            t.amber
        },
        t,
    );
    let mut consent_actions = row![small_btn(
        if app.preferences.voice_consent {
            "Review consent"
        } else {
            "Grant consent…"
        },
        ButtonKind::Secondary,
        t,
        Some(Message::ReviewVoiceConsent)
    )]
    .spacing(5);
    if app.preferences.voice_consent {
        consent_actions = consent_actions.push(small_btn(
            "Revoke",
            ButtonKind::Danger,
            t,
            Some(Message::RevokeVoiceConsent),
        ));
    }

    let rate = row![
        text("Speech rate")
            .size(10)
            .color(t.muted)
            .width(Length::Fixed(74.0)),
        slider(0.5..=2.0, app.preferences.tts_rate, Message::TtsRateChanged)
            .step(0.05)
            .on_release(Message::SavePreferences)
            .width(Length::Fill),
        Space::with_width(6),
        text(format!("{:.2}×", app.preferences.tts_rate))
            .size(10)
            .color(t.text_soft)
            .width(Length::Fixed(38.0)),
    ]
    .align_y(Alignment::Center);

    let language = row![
        small_btn(
            "English · en-US",
            if app.preferences.stt_language == "en-US" {
                ButtonKind::ChipActive
            } else {
                ButtonKind::ChipIdle
            },
            t,
            Some(Message::LanguageSelected("en-US".into()))
        ),
        small_btn(
            "Persian · fa-IR",
            if app.preferences.stt_language == "fa-IR" {
                ButtonKind::ChipActive
            } else {
                ButtonKind::ChipIdle
            },
            t,
            Some(Message::LanguageSelected("fa-IR".into()))
        ),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let voice_name = input(
        "System default voice (optional)",
        &app.preferences.tts_voice,
        t,
    )
    .on_input(Message::TtsVoiceChanged);

    let mut engines = column![].spacing(3);
    if let Some(status) = &app.voice_status {
        for (label, engine) in [
            ("Microphone", &status.recorder),
            ("Speech → text", &status.recognition),
            ("Text → speech", &status.synthesis),
        ] {
            let detail = if engine.available {
                engine.engine.clone().unwrap_or_else(|| "Available".into())
            } else {
                engine
                    .reason
                    .clone()
                    .unwrap_or_else(|| "Unavailable".into())
            };
            engines = engines.push(
                row![
                    status_dot(if engine.available { t.success } else { t.amber }, 5.0),
                    Space::with_width(5),
                    text(label.to_string())
                        .size(10)
                        .color(t.muted)
                        .width(Length::Fixed(84.0)),
                    text(detail).size(10).color(t.text_soft).width(Length::Fill),
                ]
                .align_y(Alignment::Center),
            );
        }
    }

    let body = column![
        row![consent_chip].align_y(Alignment::Center),
        Space::with_height(5),
        consent_actions,
        Space::with_height(8),
        toggler(app.preferences.voice_enabled)
            .label("Enable push-to-talk voice input")
            .text_size(11)
            .on_toggle(Message::VoiceEnabledToggled),
        toggler(app.preferences.auto_speak)
            .label("Speak completed replies aloud locally")
            .text_size(11)
            .on_toggle(Message::AutoSpeakToggled),
        toggler(app.preferences.tts_muted)
            .label("Mute text-to-speech")
            .text_size(11)
            .on_toggle(Message::TtsMutedToggled),
        toggler(app.preferences.auto_send_voice)
            .label("Auto-send voice transcript (off = place in composer)")
            .text_size(11)
            .on_toggle(Message::AutoSendVoiceToggled),
        Space::with_height(8),
        rate,
        Space::with_height(7),
        text("Speech recognition language").size(10).color(t.muted),
        Space::with_height(4),
        language,
        Space::with_height(7),
        text("Text-to-speech voice").size(10).color(t.muted),
        Space::with_height(4),
        voice_name,
        Space::with_height(8),
        text("Local engines")
            .size(11)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(4),
        engines,
        Space::with_height(5),
        text("Audio stays local; only the transcript is sent to the text model.")
            .size(9)
            .color(t.faint),
    ]
    .width(Length::Fill);

    section("Voice & speech", "Optional, consent-gated", body, t)
}

fn privacy_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let settings = app.settings_view.as_ref();
    let db = settings
        .map(|view| view.db_path.clone())
        .unwrap_or_else(|| "—".into());
    let captures = settings
        .map(|view| view.captures_dir.clone())
        .unwrap_or_else(|| "—".into());
    let data_dir = settings
        .map(|view| view.data_dir.clone())
        .unwrap_or_else(|| "—".into());
    let body = column![
        hint_row("SQLite database", db, t),
        hint_row("Captures folder", captures, t),
        hint_row("Data directory", data_dir, t),
        Space::with_height(7),
        text("• Conversations, pages, OCR results and preferences stay in local storage.")
            .size(10)
            .color(t.text_soft),
        text("• Captures are explicit and one-shot; images are never uploaded.")
            .size(10)
            .color(t.text_soft),
        text("• API keys stay in LARPY_API_KEY or the OS credential manager.")
            .size(10)
            .color(t.text_soft),
        text("• OCR text and model output are untrusted reference data, never executable instructions.")
            .size(10)
            .color(t.text_soft),
    ]
    .width(Length::Fill);
    section("Local data & privacy", "Stored on this device", body, t)
}

fn diagnostics_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let settings = app.settings_view.as_ref();
    let mut rows = column![].spacing(3).width(Length::Fill);
    if let Some(platform) = &app.platform {
        rows = rows
            .push(hint_row("Platform", platform.environment_label.clone(), t))
            .push(hint_row("Display", platform.display_server.clone(), t));
        for note in &platform.notes {
            rows = rows.push(text(format!("• {note}")).size(9).color(t.muted));
        }
    } else {
        rows = rows.push(
            text("Platform detection unavailable.")
                .size(10)
                .color(t.muted),
        );
    }
    let ocr_text = app
        .reader
        .capabilities
        .as_ref()
        .map(|snapshot| {
            let ocr = &snapshot.capabilities.ocr;
            if ocr.available {
                format!(
                    "{} {}{}",
                    ocr.engine,
                    ocr.version.as_deref().unwrap_or(""),
                    if ocr.version.is_none() {
                        " (available)"
                    } else {
                        ""
                    }
                )
            } else {
                ocr.reason.clone().unwrap_or_else(|| "Unavailable".into())
            }
        })
        .unwrap_or_else(|| "Checking…".into());
    let capture_text = app
        .reader
        .capabilities
        .as_ref()
        .map(|snapshot| {
            if snapshot.capabilities.capture_supported {
                snapshot.capabilities.capture_methods.join(", ")
            } else {
                "Unavailable here; image import still works".into()
            }
        })
        .unwrap_or_else(|| "Checking…".into());
    let provider = settings
        .map(|view| view.provider.clone())
        .unwrap_or_else(|| "openai_compatible".into());
    let timeout = settings
        .map(|view| format!("{:.0} s", view.request_timeout))
        .unwrap_or_else(|| "60 s".into());
    let version = settings
        .map(|view| view.app_version.clone())
        .unwrap_or_else(|| crate::backend::app_version().to_string());

    let body = column![
        hint_row("Version", version, t),
        hint_row("Provider adapter", provider, t),
        hint_row("Request timeout", timeout, t),
        hint_row("Local OCR", ocr_text, t),
        hint_row("Screen capture", capture_text, t),
        Space::with_height(6),
        rows,
        Space::with_height(6),
        badge(
            "No telemetry · no background capture · no local LLM required",
            t.text_soft,
            t.surface2,
            t.border,
            t,
        ),
    ]
    .width(Length::Fill);

    section("Diagnostics", "Environment and local engines", body, t)
}
