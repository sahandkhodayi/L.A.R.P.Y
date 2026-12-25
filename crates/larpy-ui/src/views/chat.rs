//! Conversation workspace view.

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use crate::app::{App, Message, View, CHAT_SCROLL_ID};
use crate::mascot::mascot;
use crate::theme::{container_style, ButtonKind};
use crate::views::message::message_bubble;
use crate::views::view_shell;
use crate::widgets::{bold_font, btn, input, small_btn, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let title = app
        .active_conversation
        .as_ref()
        .map(|conversation| conversation.title.clone())
        .unwrap_or_else(|| "New conversation".into());
    let actions = row![
        btn(
            "+ New chat",
            ButtonKind::Secondary,
            t,
            (!app.streaming).then_some(Message::NewChat)
        ),
        btn(
            "Reader",
            ButtonKind::Ghost,
            t,
            Some(Message::Navigate(View::Reader))
        ),
    ]
    .spacing(6)
    .into();

    let narrow_history: Element<'_, Message> = if app.narrow {
        let mut history_rows = column![].spacing(3);
        if app.conversations.is_empty() {
            history_rows = history_rows.push(text("No conversations yet.").size(11).color(t.muted));
        } else {
            for summary in app.conversations.iter().take(12) {
                let active = app
                    .active_conversation
                    .as_ref()
                    .map(|current| current.id == summary.conversation.id)
                    .unwrap_or(false);
                history_rows = history_rows.push(crate::views::conversation_item(
                    app,
                    summary.conversation.title.clone(),
                    summary.message_count,
                    summary.conversation.updated_at,
                    summary.conversation.id,
                    active,
                ));
            }
        }
        container(
            column![
                text("Conversations").size(10).color(t.muted),
                Space::with_height(5),
                scrollable(history_rows).height(Length::Fixed(110.0)),
            ]
            .width(Length::Fill),
        )
        .padding(10)
        .width(Length::Fill)
        .style(container_style(Some(t.surface1), Some(t.border), 9.0))
        .into()
    } else {
        Space::with_height(0).into()
    };

    let messages_area: Element<'_, Message> = if app.messages.is_empty() {
        let suggestions = [
            "Explain how neural networks learn, step by step",
            "Solve a calculus problem and show every step",
            "Turn my notes into a study plan",
            "Summarize this page for a quiz",
        ];
        let mut suggestion_buttons = column![].spacing(6);
        for suggestion in suggestions {
            suggestion_buttons = suggestion_buttons.push(btn(
                suggestion,
                ButtonKind::ChipIdle,
                t,
                Some(Message::UseSuggestion(suggestion.to_string())),
            ));
        }
        container(
            column![
                mascot(
                    app.assistant_state,
                    app.animation_phase,
                    app.reduced_motion(),
                    t,
                    150.0
                ),
                Space::with_height(8),
                text("Start a conversation")
                    .size(20)
                    .color(t.text)
                    .font(bold_font()),
                Space::with_height(4),
                text("Ask a question, work through a problem, or send a saved Reader page to the text-only model. Nothing is uploaded until you send a message.")
                    .size(12)
                    .color(t.muted),
                Space::with_height(14),
                suggestion_buttons,
            ]
            .align_x(Alignment::Center)
            .max_width(520),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(20)
        .into()
    } else {
        let mut items = column![].spacing(10).width(Length::Fill);
        for (index, message) in app.messages.iter().enumerate() {
            items = items.push(message_bubble(app, message, index));
        }
        scrollable(
            column![items, Space::with_height(12)]
                .width(Length::Fill)
                .padding([14, 18]),
        )
        .id(scrollable::Id::new(CHAT_SCROLL_ID))
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
    };

    let error_card: Element<'_, Message> = match &app.chat_error {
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

    let composer = container(
        column![
            error_card,
            if app.chat_error.is_some() {
                Space::with_height(8)
            } else {
                Space::with_height(0)
            },
            row![
                input(
                    if app.streaming {
                        "Generating… (Enter is disabled until Stop)"
                    } else {
                        "Message L.A.R.P.Y. — Enter to send"
                    },
                    &app.composer,
                    t
                )
                .on_input(Message::ComposerChanged)
                .on_submit_maybe((!app.streaming).then_some(Message::ComposerSubmit)),
                Space::with_width(8),
                if app.streaming {
                    btn(
                        "Stop",
                        ButtonKind::Danger,
                        t,
                        Some(Message::StopGeneration)
                    )
                } else {
                    btn(
                        "Send",
                        ButtonKind::Primary,
                        t,
                        (!app.composer.trim().is_empty()).then_some(Message::ComposerSubmit),
                    )
                },
            ]
            .align_y(Alignment::Center),
            Space::with_height(6),
            row![
                text(if app.streaming {
                    "Streaming response… Esc or Stop cancels; partial replies stay visible but are never saved."
                } else {
                    "Enter sends · Esc cancels generation · Ctrl+N new chat · Ctrl+K search · Hold top-bar PTT or Ctrl+Shift+Space to talk"
                })
                .size(10)
                .color(t.faint)
                .width(Length::Fill),
                text(format!(
                    "{} · {}",
                    app.assistant_state.label(),
                    if app.capabilities.supports_vision { "vision" } else { "text-only route" }
                ))
                .size(10)
                .color(t.muted),
            ]
            .align_y(Alignment::Center),
        ]
        .width(Length::Fill)
        .padding([10, 18]),
    )
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 0.0));

    let content = column![
        narrow_history,
        if app.narrow {
            Space::with_height(8)
        } else {
            Space::with_height(0)
        },
        messages_area,
        composer,
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    view_shell(app, "Chat", title, actions, content.into())
}
