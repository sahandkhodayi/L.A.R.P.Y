//! Compact companion conversation: greeting/quick actions, message stream, composer.

use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, text, text_editor, Space,
};
use iced::{
    keyboard::{key::Named, Key},
    Alignment, Element, Length,
};

use crate::app::{App, Message, QuickAction, View, CHAT_SCROLL_ID};
use crate::mascot::mascot;
use crate::theme::{button_style, container_style, text_editor_style, ButtonKind, Tokens};
use crate::views::message::message_bubble;
use crate::widgets::{bold_font, btn, icon_btn, status_dot, tool_btn};

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let expanded = app.expanded_layout();

    let area: Element<'_, Message> = if app.messages.is_empty() {
        empty_state(app)
    } else {
        let mut items = column![]
            .spacing(if expanded { 16 } else { 12 })
            .width(Length::Fill);
        for (index, message) in app.messages.iter().enumerate() {
            items = items.push(message_bubble(app, message, index));
        }
        let content = container(items)
            .width(Length::Fill)
            .max_width(if expanded { 700.0 } else { 560.0 })
            .padding([12, 14]);
        scrollable(
            container(content)
                .width(Length::Fill)
                .center_x(Length::Fill),
        )
        .id(scrollable::Id::new(CHAT_SCROLL_ID))
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
    };

    let error_strip: Element<'_, Message> = match &app.chat_error {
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
        .padding([5, 10])
        .width(Length::Fill)
        .style(container_style(Some(t.error_dim), Some(t.error), 0.0))
        .into(),
        None => Space::with_height(0).into(),
    };

    column![area, error_strip, composer(app),]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn empty_state(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let expanded = app.expanded_layout();
    let state = app.assistant_state;
    let greeting = column![
        text("Hi, I'm L.A.R.P.Y.")
            .size(if expanded { 20 } else { 17 })
            .color(t.text)
            .font(bold_font()),
        Space::with_height(3),
        text("Your desktop companion. Ask anything, or capture a page to read locally.")
            .size(11)
            .color(t.muted),
    ];
    let hero = row![
        mascot(state, app.animation_phase, app.reduced_motion(), t, 64.0),
        Space::with_width(10),
        greeting,
    ]
    .align_y(Alignment::Center);

    let actions = quick_actions(app, t, expanded);

    let mut content = column![
        hero,
        Space::with_height(if expanded { 14 } else { 12 }),
        text("QUICK ACTIONS")
            .size(9)
            .color(t.faint)
            .font(bold_font()),
        Space::with_height(6),
        actions,
        Space::with_height(10),
        text("Screen captures and imported images stay on this device. OCR extracts text and LaTeX locally; only reviewed text is sent to the model when you press Send to model.")
            .size(10)
            .color(t.faint),
    ]
    .spacing(0)
    .width(Length::Fill);

    if let Some(workflow) = app.active_workflow {
        content = content.push(Space::with_height(8));
        content = content.push(
            container(
                row![
                    status_dot(t.accent, 6.0),
                    Space::with_width(6),
                    text(format!(
                        "{} mode is active — type below and press Enter.",
                        workflow.label()
                    ))
                    .size(11)
                    .color(t.accent_soft)
                    .width(Length::Fill),
                    icon_btn("×", ButtonKind::Ghost, t, Some(Message::ClearWorkflow)),
                ]
                .align_y(Alignment::Center),
            )
            .padding([5, 8])
            .width(Length::Fill)
            .style(container_style(
                Some(t.accent_dim),
                Some(t.border_accent),
                9.0,
            )),
        );
    }

    container(
        container(content)
            .width(Length::Fill)
            .max_width(if expanded { 640.0 } else { 520.0 }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .padding(if expanded { [22, 20] } else { [10, 12] })
    .into()
}

fn quick_actions(app: &App, t: Tokens, expanded: bool) -> Element<'_, Message> {
    let columns = if expanded { 3 } else { 2 };
    let mut rows = column![].spacing(6).width(Length::Fill);
    for chunk in QuickAction::ALL.chunks(columns) {
        let mut line = row![].spacing(6).width(Length::Fill);
        for action in chunk {
            line = line.push(quick_action_button(app, *action, t));
        }
        for _ in chunk.len()..columns {
            line = line.push(Space::with_width(Length::FillPortion(1)));
        }
        rows = rows.push(line);
    }
    rows.into()
}

fn quick_action_button(app: &App, action: QuickAction, t: Tokens) -> Element<'_, Message> {
    let active = app.active_workflow == Some(action);
    let captured = action == QuickAction::CaptureRead;
    let fg = if active || captured {
        t.accent_soft
    } else {
        t.text_soft
    };
    let kind = if active {
        ButtonKind::ChipActive
    } else if captured {
        ButtonKind::Secondary
    } else {
        ButtonKind::ChipIdle
    };
    button(
        row![
            text(action.glyph()).size(13).color(if active || captured {
                t.accent
            } else {
                t.muted
            }),
            Space::with_width(6),
            text(action.label()).size(11).color(fg),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::FillPortion(1))
    .padding([8, 9])
    .style(button_style(t, kind))
    .on_press(Message::QuickAction(action))
    .clip(true)
    .into()
}

fn composer(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let expanded = app.expanded_layout();
    let streaming = app.streaming;
    let listening = app.voice_listening
        || matches!(
            app.assistant_state,
            larpy_core::state::AssistantState::Listening
        );
    let has_text = !app.composer_text().trim().is_empty();

    let placeholder = if listening {
        "Listening… tap Voice again to finish"
    } else if app.capture_in_progress {
        "Selecting a screen region…"
    } else if streaming {
        "Generating… press Stop or Esc to cancel"
    } else if let Some(workflow) = app.active_workflow {
        match workflow {
            QuickAction::MathTutor => "Type a math question or paste an equation…",
            QuickAction::Explain => "What should I explain?",
            QuickAction::Summarize => "Paste text or a topic to summarize…",
            QuickAction::StudyQuiz => "What should we study or quiz?",
            _ => "Message L.A.R.P.Y. — Enter to send",
        }
    } else {
        "Message L.A.R.P.Y. — Enter to send, Shift+Enter for a new line"
    };

    let editor = text_editor(&app.composer)
        .placeholder(placeholder)
        .on_action(Message::ComposerAction)
        .key_binding(move |press| {
            let enter = matches!(&press.key, Key::Named(Named::Enter));
            if enter && !press.modifiers.shift() {
                if streaming {
                    None
                } else {
                    Some(text_editor::Binding::Custom(Message::ComposerSubmit))
                }
            } else if enter && press.modifiers.shift() {
                Some(text_editor::Binding::Enter)
            } else {
                text_editor::Binding::from_key_press(press)
            }
        })
        .padding([8, 10])
        .size(13)
        .height(Length::Fixed(if expanded { 66.0 } else { 54.0 }))
        .style(text_editor_style(t));

    let workflow_chip: Element<'_, Message> = match app.active_workflow {
        Some(workflow) => container(
            row![
                text(workflow.glyph()).size(11).color(t.accent),
                Space::with_width(5),
                text(format!("{} mode", workflow.label()))
                    .size(10)
                    .color(t.accent_soft)
                    .width(Length::Fill),
                icon_btn("×", ButtonKind::Ghost, t, Some(Message::ClearWorkflow)),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([2, 4])
        .width(Length::Fill)
        .style(container_style(Some(t.accent_dim), None, 7.0))
        .into(),
        None => Space::with_height(0).into(),
    };

    let toolbar = row![
        tool_btn(
            "▤",
            "Read",
            app.view == View::Reader,
            t,
            Some(Message::Navigate(View::Reader)),
        ),
        tool_btn(
            "⌖",
            "Capture",
            app.capture_in_progress,
            t,
            (!app.capture_in_progress).then_some(Message::StartCapture),
        ),
        tool_btn(
            "◉",
            if listening { "Listening" } else { "Voice" },
            listening,
            t,
            Some(Message::ToggleVoice),
        ),
        if matches!(
            app.assistant_state,
            larpy_core::state::AssistantState::Speaking
        ) {
            tool_btn("■", "Stop voice", false, t, Some(Message::StopSpeaking))
        } else {
            Space::with_width(0).into()
        },
        horizontal_space(),
        if streaming {
            btn("Stop", ButtonKind::Danger, t, Some(Message::StopGeneration))
        } else {
            btn(
                "Send ↑",
                ButtonKind::Primary,
                t,
                (has_text && !app.capture_in_progress).then_some(Message::ComposerSubmit),
            )
        },
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let hint = row![
        text(if expanded {
            "Enter sends · Shift+Enter newline · Esc cancels · Ctrl+Shift+S capture · Ctrl+K history"
        } else {
            "Enter send · Shift+Enter newline · Esc stop"
        })
        .size(9)
        .color(t.faint)
        .width(Length::Fill),
        text(if app.capabilities.supports_vision {
            "vision route"
        } else {
            "text-only route"
        })
        .size(9)
        .color(t.faint),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let inner = column![
        workflow_chip,
        editor,
        Space::with_height(6),
        toolbar,
        Space::with_height(4),
        hint,
    ]
    .spacing(0)
    .width(Length::Fill);

    container(
        container(inner)
            .width(Length::Fill)
            .max_width(if expanded { 700.0 } else { 560.0 }),
    )
    .width(Length::Fill)
    .center_x(Length::Fill)
    .padding([8, if expanded { 20 } else { 10 }])
    .style(container_style(Some(t.surface0), Some(t.border), 0.0))
    .into()
}
