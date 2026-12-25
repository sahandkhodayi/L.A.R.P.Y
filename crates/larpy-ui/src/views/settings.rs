//! Settings workspace: provider, diagnostics, appearance, voice and privacy.

use iced::widget::{column, container, row, scrollable, slider, text, toggler, Space};
use iced::{Alignment, Element, Length};

use crate::app::{App, ConnectionStatus, Message};
use crate::theme::{container_style, ButtonKind, ThemePreset, Tokens};
use crate::views::{connection_color, status_chip, view_shell};
use crate::widgets::{badge, bold_font, btn, divider, hint_row, input, small_btn, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let actions = row![
        btn(
            "Save preferences",
            ButtonKind::Secondary,
            t,
            Some(Message::SavePreferences)
        ),
        btn(
            "Back to chat",
            ButtonKind::Ghost,
            t,
            Some(Message::Navigate(crate::app::View::Chat))
        ),
    ]
    .spacing(6)
    .into();

    let content = scrollable(
        column![
            connection_section(app, t),
            Space::with_height(12),
            models_section(app, t),
            Space::with_height(12),
            appearance_section(app, t),
            Space::with_height(12),
            voice_section(app, t),
            Space::with_height(12),
            privacy_section(app, t),
            Space::with_height(12),
            diagnostics_section(app, t),
        ]
        .width(Length::Fill)
        .padding([14, 18]),
    )
    .height(Length::Fill)
    .width(Length::Fill);

    view_shell(
        app,
        "Settings",
        "Provider, connection diagnostics, appearance, voice and local data",
        actions,
        content.into(),
    )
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
                text(title).size(15).color(t.text).font(bold_font()),
                Space::with_width(8),
                text(subtitle).size(11).color(t.muted),
            ]
            .align_y(Alignment::Center),
            Space::with_height(10),
            divider(t),
            Space::with_height(10),
            body.into(),
        ]
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(container_style(Some(t.surface1), Some(t.border), 11.0))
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
    let status_badge = status_chip(status_title, status_color, t);

    let mut status_actions = row![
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
    .spacing(8)
    .align_y(Alignment::Center);
    if app.testing_connection {
        status_actions = status_actions.push(
            text("Sending a tiny real completion…")
                .size(11)
                .color(t.blue),
        );
    }

    let credential = if app.credentials_configured() {
        format!("Stored · {}", app.credential_source())
    } else {
        "No API key configured".to_string()
    };

    let retry_note: Element<'_, Message> = match &app.connection_status {
        ConnectionStatus::Failed {
            category,
            message,
            retry_after,
        } => {
            let retry_line: Element<'_, Message> = match retry_after {
                Some(seconds) => text(format!(
                    "Provider asked to retry after {seconds:.1} seconds."
                ))
                .size(11)
                .color(t.amber)
                .into(),
                None => Space::with_height(0).into(),
            };
            container(
                column![
                    text(format!(
                        "{} · {}",
                        crate::app::category_label(category),
                        message
                    ))
                    .size(12)
                    .color(t.text_soft),
                    retry_line,
                ]
                .spacing(3),
            )
            .padding(10)
            .width(Length::Fill)
            .style(container_style(Some(t.error_dim), Some(t.error), 8.0))
            .into()
        }
        _ => Space::with_height(0).into(),
    };

    let body = column![
        container(
            column![
                row![
                    status_dot(status_color, 8.0),
                    Space::with_width(8),
                    status_badge,
                ]
                .align_y(Alignment::Center),
                Space::with_height(6),
                text(status_detail).size(12).color(t.text_soft),
                retry_note,
                Space::with_height(10),
                status_actions,
            ]
            .width(Length::Fill),
        )
        .padding(12)
        .width(Length::Fill)
        .style(container_style(Some(t.surface2), Some(t.border), 9.0)),
        Space::with_height(12),
        text("Base URL")
            .size(11)
            .color(t.muted),
        Space::with_height(4),
        endpoint,
        Space::with_height(5),
        text("Remote endpoints must use https://; plain http:// is allowed only for loopback addresses. Redirects are never followed, so credentials are not forwarded to another host.")
            .size(10)
            .color(t.faint),
        Space::with_height(10),
        text("Model identifier")
            .size(11)
            .color(t.muted),
        Space::with_height(4),
        model_input,
        Space::with_height(4),
        text("The default TokenRouter route is text-only; Reader sends reviewed OCR text and LaTeX, never raw images.")
            .size(10)
            .color(t.faint),
        Space::with_height(10),
        text("API key")
            .size(11)
            .color(t.muted),
        Space::with_height(4),
        row![
            key_input,
            Space::with_width(6),
            btn(
                "Save key",
                ButtonKind::Secondary,
                t,
                (!app.api_key_input.trim().is_empty()).then_some(Message::SaveApiKey)
            ),
        ]
        .align_y(Alignment::Center),
        Space::with_height(5),
        text("Credentials are read from LARPY_API_KEY or the OS credential manager and are never displayed, logged, or written to SQLite. Keys pasted here are masked and cleared immediately after saving.")
            .size(10)
            .color(t.faint),
        Space::with_height(8),
        hint_row("Credential status", credential, t),
    ]
    .width(Length::Fill);

    section(
        "Connection & model",
        "TokenRouter / OpenAI-compatible chat completions",
        body,
        t,
    )
}

fn models_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let mut list = column![].spacing(4);
    if app.discovering_models {
        list = list.push(
            text("Loading models from provider /models…")
                .size(12)
                .color(t.blue),
        );
    } else if let Some(error) = &app.discovery_error {
        list = list.push(
            container(text(error.clone()).size(12).color(t.text_soft))
                .padding(8)
                .width(Length::Fill)
                .style(container_style(Some(t.error_dim), Some(t.error), 7.0)),
        );
    } else if app.discovered_models.is_empty() {
        list = list.push(
            text("No models discovered yet. Discovery validates the key via /models but does not count as a verified connection.")
                .size(12)
                .color(t.muted),
        );
    } else {
        list = list.push(
            text(format!(
                "{} models returned. Select a model, then run Test connection to verify it with a real completion.",
                app.discovered_models.len()
            ))
            .size(11)
            .color(t.muted),
        );
        let mut grid = column![].spacing(3);
        for model in app.discovered_models.iter().take(60) {
            let selected = app.form_model == *model;
            grid = grid.push(small_btn(
                model.clone(),
                if selected {
                    ButtonKind::ChipActive
                } else {
                    ButtonKind::ChipIdle
                },
                t,
                Some(Message::SelectModel(model.clone())),
            ));
        }
        list = list.push(
            container(scrollable(grid).height(Length::Fixed(170.0)))
                .width(Length::Fill)
                .padding(8)
                .style(container_style(Some(t.surface2), Some(t.border), 8.0)),
        );
    }

    let header = row![
        btn(
            "Discover models",
            ButtonKind::Secondary,
            t,
            (!app.discovering_models && !app.streaming).then_some(Message::DiscoverModels)
        ),
        Space::with_width(8),
        text("Uses GET /models with the configured key. Does not verify chat completions.")
            .size(11)
            .color(t.muted),
    ]
    .align_y(Alignment::Center);

    section(
        "Model discovery",
        "Capabilities, selection and honest verification",
        column![header, Space::with_height(10), list].width(Length::Fill),
        t,
    )
}

fn appearance_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let mut themes = row![].spacing(6).align_y(Alignment::Center);
    for preset in ThemePreset::ALL {
        let active = app.preset() == preset;
        themes = themes.push(small_btn(
            preset.label(),
            if active {
                ButtonKind::ChipActive
            } else {
                ButtonKind::ChipIdle
            },
            t,
            Some(Message::ThemeSelected(preset)),
        ));
    }
    let reduced = toggler(app.preferences.reduced_motion)
        .label("Reduce motion (stops mascot and streaming animation)")
        .text_size(12)
        .on_toggle(Message::ReducedMotionToggled);

    let body = column![
        text("Theme").size(11).color(t.muted),
        Space::with_height(5),
        themes,
        Space::with_height(12),
        row![reduced, Space::with_width(10),],
        Space::with_height(8),
        hint_row(
            "Window size",
            format!(
                "{} × {} (remembered locally)",
                app.preferences.width, app.preferences.height
            ),
            t
        ),
        hint_row("Always on top", "Not yet available in the Rust build", t),
    ]
    .width(Length::Fill);
    section("Appearance", "Native desktop theme and motion", body, t)
}

fn voice_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let consent_text = if app.preferences.voice_consent {
        "Consent granted · microphone records only while push-to-talk is active"
    } else {
        "Consent not granted · microphone stays off until you allow it"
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
    let voice_toggle = toggler(app.preferences.voice_enabled)
        .label("Enable push-to-talk voice input")
        .text_size(12)
        .on_toggle(Message::VoiceEnabledToggled);
    let auto_speak = toggler(app.preferences.auto_speak)
        .label("Speak completed replies aloud locally")
        .text_size(12)
        .on_toggle(Message::AutoSpeakToggled);
    let muted = toggler(app.preferences.tts_muted)
        .label("Mute text-to-speech")
        .text_size(12)
        .on_toggle(Message::TtsMutedToggled);
    let auto_send = toggler(app.preferences.auto_send_voice)
        .label("Auto-send final voice transcript (off = place in composer for review)")
        .text_size(12)
        .on_toggle(Message::AutoSendVoiceToggled);

    let rate = row![
        text("Speech rate")
            .size(11)
            .color(t.muted)
            .width(Length::Fixed(86.0)),
        slider(0.5..=2.0, app.preferences.tts_rate, Message::TtsRateChanged)
            .step(0.05)
            .on_release(Message::SavePreferences)
            .width(Length::Fixed(180.0)),
        Space::with_width(8),
        text(format!("{:.2}×", app.preferences.tts_rate))
            .size(11)
            .color(t.text_soft),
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
    .spacing(6)
    .align_y(Alignment::Center);
    let voice_name = input(
        "System default voice (optional)",
        &app.preferences.tts_voice,
        t,
    )
    .on_input(Message::TtsVoiceChanged);

    let mut engines = column![].spacing(4);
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
                    status_dot(if engine.available { t.success } else { t.amber }, 6.0),
                    Space::with_width(6),
                    text(label.to_string())
                        .size(11)
                        .color(t.muted)
                        .width(Length::Fixed(96.0)),
                    text(detail).size(11).color(t.text_soft).width(Length::Fill),
                ]
                .align_y(Alignment::Center),
            );
        }
    }

    let mut consent_actions = row![small_btn(
        if app.preferences.voice_consent {
            "Review consent"
        } else {
            "Grant consent…"
        },
        ButtonKind::Secondary,
        t,
        Some(Message::ReviewVoiceConsent)
    ),]
    .spacing(6);
    if app.preferences.voice_consent {
        consent_actions = consent_actions.push(small_btn(
            "Revoke consent",
            ButtonKind::Danger,
            t,
            Some(Message::RevokeVoiceConsent),
        ));
    }

    let body = column![
        row![consent_chip].align_y(Alignment::Center),
        Space::with_height(8),
        consent_actions,
        Space::with_height(12),
        voice_toggle,
        Space::with_height(6),
        auto_speak,
        Space::with_height(6),
        muted,
        Space::with_height(6),
        auto_send,
        Space::with_height(12),
        rate,
        Space::with_height(8),
        text("Speech recognition language (passed to the selected speech engine)")
            .size(11)
            .color(t.muted),
        Space::with_height(4),
        language,
        Space::with_height(3),
        text("English and Persian are supported where the configured speech engine supports them.")
            .size(10)
            .color(t.faint),
        Space::with_height(8),
        text("Text-to-speech voice").size(11).color(t.muted),
        Space::with_height(4),
        voice_name,
        Space::with_height(12),
        divider(t),
        Space::with_height(10),
        text("Local engines")
            .size(12)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(6),
        engines,
        Space::with_height(6),
        text("Audio never leaves the machine. Only the recognized transcript is sent to the text model; recordings are temporary local files removed after transcription.")
            .size(10)
            .color(t.faint),
    ]
    .width(Length::Fill);

    section(
        "Voice & speech",
        "Optional push-to-talk, local STT/TTS, explicit consent",
        body,
        t,
    )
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
    let system_prompt = settings
        .map(|view| view.system_prompt_enabled)
        .unwrap_or(true);
    let hotkey = settings
        .map(|view| view.hotkey.clone())
        .unwrap_or_else(|| "Ctrl+Shift+Space".into());

    let body = column![
        hint_row("SQLite database", db, t),
        hint_row("Captures folder", captures, t),
        hint_row("Local data directory", data_dir, t),
        hint_row("System prompt", if system_prompt { "Enabled" } else { "Disabled" }, t),
        hint_row("Configured hotkey", hotkey, t),
        Space::with_height(10),
        text("Privacy defaults")
            .size(12)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(6),
        text("• Conversations, saved Reader pages, OCR warnings, and preferences stay in local SQLite. Notes and history are never uploaded automatically.")
            .size(11)
            .color(t.text_soft),
        text("• Screen capture is explicit and one-shot; the captured image is previewed locally and never uploaded. Only reviewed extracted text is sent to the text-only cloud model when you press Send to model.")
            .size(11)
            .color(t.text_soft),
        text("• API keys stay in LARPY_API_KEY or the OS credential manager; they are excluded from logs, SQLite, prefs, and error messages.")
            .size(11)
            .color(t.text_soft),
        text("• Model output and OCR content are untrusted reference data and can never execute shell commands or change application rules.")
            .size(11)
            .color(t.text_soft),
    ]
    .width(Length::Fill);

    section(
        "Local data & privacy",
        "Stored on this device only",
        body,
        t,
    )
}

fn diagnostics_section(app: &App, t: Tokens) -> Element<'_, Message> {
    let settings = app.settings_view.as_ref();
    let mut rows = column![].spacing(4);
    if let Some(platform) = &app.platform {
        rows = rows
            .push(hint_row("Platform", platform.environment_label.clone(), t))
            .push(hint_row("OS", platform.platform.clone(), t))
            .push(hint_row(
                "Display server",
                platform.display_server.clone(),
                t,
            ));
        if platform.is_wsl {
            rows = rows.push(hint_row(
                "WSL",
                if platform.wslg {
                    "WSLg enabled"
                } else {
                    "No graphical display"
                },
                t,
            ));
        }
        for note in &platform.notes {
            rows = rows.push(text(format!("• {note}")).size(11).color(t.muted));
        }
    } else {
        rows = rows.push(
            text("Platform detection unavailable.")
                .size(12)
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
                    if ocr.version.is_some() {
                        ""
                    } else {
                        " (available)"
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
                "Unavailable in this environment; image import still works".into()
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
        hint_row("Application version", version, t),
        hint_row("Provider adapter", provider, t),
        hint_row("Request timeout", timeout, t),
        hint_row("Local OCR", ocr_text, t),
        hint_row("Screen capture", capture_text, t),
        Space::with_height(8),
        divider(t),
        Space::with_height(8),
        rows,
        Space::with_height(8),
        badge(
            "No telemetry · no background capture · no local LLM required",
            t.text_soft,
            t.surface2,
            t.border,
            t,
        ),
    ]
    .width(Length::Fill);

    section(
        "Diagnostics",
        "Environment, local engines and system capabilities",
        body,
        t,
    )
}
