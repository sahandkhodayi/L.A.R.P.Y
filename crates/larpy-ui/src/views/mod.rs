//! Root compact companion shell: header, banner, views, history drawer and overlays.

pub mod companion;
pub mod message;
pub mod modals;
pub mod reader;
pub mod settings;

use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, stack, text, Space,
    TextInput,
};
use iced::{Alignment, Color, Element, Length};

use crate::app::{App, ConnectionStatus, Message, View, SEARCH_INPUT_ID};
use crate::mascot::mascot;
use crate::theme::{button_style, container_style, ButtonKind, Tokens};
use crate::widgets::{badge, bold_font, icon_btn, input, small_btn, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    if let Some(fatal) = &app.fatal_error {
        return fatal_view(app, fatal);
    }
    if !app.bootstrapped {
        return loading_view(app);
    }
    let t = app.tokens();
    let main: Element<'_, Message> = match app.view {
        View::Companion => companion::view(app),
        View::Reader => reader::view(app),
        View::Settings => settings::view(app),
    };
    let base = container(
        column![header(app), banner(app), main]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(container_style(Some(t.bg), None, 0.0));

    let mut layers: Vec<Element<'_, Message>> = vec![base.into()];
    if app.history_open && app.reader.file_picker.is_none() && app.modal.is_none() {
        layers.push(history_dim(app));
        layers.push(history_overlay(app));
    }
    if let Some(modal) = &app.modal {
        layers.push(modals::view(app, modal));
    } else if app.reader.file_picker.is_some() {
        layers.push(modals::file_picker_view(app));
    }
    if layers.len() == 1 {
        layers.pop().unwrap_or_else(|| Space::with_height(0).into())
    } else {
        stack(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn loading_view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let content = column![
        mascot(
            app.assistant_state,
            app.animation_phase,
            app.reduced_motion(),
            t,
            72.0
        ),
        Space::with_height(14),
        text("Starting L.A.R.P.Y.")
            .size(17)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(5),
        text("Opening local storage, Reader and voice services…")
            .size(11)
            .color(t.muted),
    ]
    .align_x(Alignment::Center);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(20)
        .style(container_style(Some(t.bg), None, 0.0))
        .into()
}

fn fatal_view<'a>(app: &'a App, fatal: &'a str) -> Element<'a, Message> {
    let t = app.tokens();
    let content = column![
        mascot(
            larpy_core::state::AssistantState::Error,
            0.0,
            true,
            t,
            56.0
        ),
        Space::with_height(12),
        text("L.A.R.P.Y. could not start")
            .size(17)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(8),
        container(text(fatal.to_string()).size(12).color(t.text_soft))
            .padding(10)
            .width(Length::Fill)
            .style(container_style(Some(t.error_dim), Some(t.error), 9.0)),
        Space::with_height(10),
        text("Check LARPY_DB_PATH permissions and disk space, then restart. Run `larpy --doctor` for diagnostics.")
            .size(11)
            .color(t.muted),
    ]
    .align_x(Alignment::Center)
    .max_width(420);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(20)
        .style(container_style(Some(t.bg), None, 0.0))
        .into()
}

fn header(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let state = app.assistant_state;
    let brand = button(
        row![
            mascot(state, app.animation_phase, app.reduced_motion(), t, 30.0),
            Space::with_width(7),
            column![
                text("L.A.R.P.Y.").size(13).color(t.text).font(bold_font()),
                row![
                    status_dot(state_color(app, state), 6.0),
                    Space::with_width(4),
                    text(state.label()).size(9).color(
                        if matches!(state, larpy_core::state::AssistantState::Offline) {
                            t.muted
                        } else {
                            t.text_soft
                        }
                    ),
                    if matches!(
                        state,
                        larpy_core::state::AssistantState::Thinking
                            | larpy_core::state::AssistantState::Working
                    ) {
                        text(if app.reduced_motion() { "" } else { " ·" })
                            .size(9)
                            .color(t.accent)
                    } else {
                        text("").size(9)
                    },
                ]
                .align_y(Alignment::Center),
            ],
        ]
        .align_y(Alignment::Center),
    )
    .padding([2, 4])
    .style(button_style(t, ButtonKind::Ghost))
    .on_press(Message::Navigate(View::Companion));

    let history_active = app.history_open;
    let controls = row![
        icon_btn("+", ButtonKind::Ghost, t, Some(Message::NewChat),),
        icon_btn(
            "☰",
            if history_active {
                ButtonKind::ChipActive
            } else {
                ButtonKind::Ghost
            },
            t,
            Some(Message::ToggleHistory),
        ),
        icon_btn(
            "▤",
            if app.view == View::Reader {
                ButtonKind::ChipActive
            } else {
                ButtonKind::Ghost
            },
            t,
            Some(Message::Navigate(View::Reader)),
        ),
        icon_btn(
            "⚙",
            if app.view == View::Settings {
                ButtonKind::ChipActive
            } else {
                ButtonKind::Ghost
            },
            t,
            Some(Message::Navigate(View::Settings)),
        ),
        icon_btn(
            if app.preferences.compact {
                "⤢"
            } else {
                "⤡"
            },
            ButtonKind::Ghost,
            t,
            Some(Message::ToggleExpanded),
        ),
        icon_btn("–", ButtonKind::Ghost, t, Some(Message::MinimizeWindow)),
        icon_btn("×", ButtonKind::Ghost, t, Some(Message::RequestClose)),
    ]
    .spacing(1)
    .align_y(Alignment::Center);

    container(
        row![brand, horizontal_space(), controls]
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding([7, 10])
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 0.0))
    .into()
}

fn banner(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let Some(banner) = &app.banner else {
        return Space::with_height(0).into();
    };
    let (bg, border, fg) = match banner.kind {
        crate::app::BannerKind::Info => (t.blue_dim, t.blue, t.text_soft),
        crate::app::BannerKind::Warning => (t.amber_dim, t.amber, t.text_soft),
        crate::app::BannerKind::Error => (t.error_dim, t.error, t.text_soft),
    };
    container(
        row![
            text(banner.text.clone())
                .size(11)
                .color(fg)
                .width(Length::Fill),
            icon_btn("×", ButtonKind::Ghost, t, Some(Message::DismissBanner)),
        ]
        .align_y(Alignment::Center)
        .spacing(6),
    )
    .width(Length::Fill)
    .padding([5, 10])
    .style(container_style(Some(bg), Some(border), 0.0))
    .into()
}

fn history_dim(app: &App) -> Element<'_, Message> {
    let _ = app;
    mouse_area(
        container(Space::new(Length::Fill, Length::Fill)).style(container_style(
            Some(Color::from_rgba(0.0, 0.0, 0.0, 0.40)),
            None,
            0.0,
        )),
    )
    .on_press(Message::CloseHistory)
    .into()
}

fn history_overlay(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let search: TextInput<'_, Message> = input("Search conversations", &app.search_query, t)
        .id(SEARCH_INPUT_ID)
        .size(12)
        .padding([7, 9])
        .on_input(Message::SearchChanged);

    let list: Element<'_, Message> = if app.visible_conversations().is_empty() {
        container(
            text(if app.search_query.trim().is_empty() {
                "No conversations yet. Start a new chat, or capture a page to read."
            } else {
                "No conversations match this search."
            })
            .size(12)
            .color(t.muted),
        )
        .padding(10)
        .into()
    } else {
        let items = app
            .visible_conversations()
            .iter()
            .map(|summary| {
                conversation_item(
                    app,
                    summary.conversation.title.clone(),
                    summary.message_count,
                    summary.conversation.updated_at,
                    summary.conversation.id,
                    app.active_conversation
                        .as_ref()
                        .map(|active| active.id == summary.conversation.id)
                        .unwrap_or(false),
                )
            })
            .collect::<Vec<_>>();
        scrollable(column(items).spacing(3).width(Length::Fill))
            .height(Length::Fill)
            .width(Length::Fill)
            .into()
    };

    let panel = container(
        column![
            row![
                text("History").size(14).color(t.text).font(bold_font()),
                horizontal_space(),
                small_btn(
                    "+ New chat",
                    ButtonKind::Secondary,
                    t,
                    Some(Message::NewChat),
                ),
                icon_btn("×", ButtonKind::Ghost, t, Some(Message::CloseHistory)),
            ]
            .align_y(Alignment::Center)
            .spacing(6),
            search,
            list,
            text(format!(
                "{} conversation(s) · stored locally",
                app.conversations.len()
            ))
            .size(10)
            .color(t.faint),
        ]
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(12)
    .style(container_style(
        Some(t.surface1),
        Some(t.border_strong),
        12.0,
    ));

    container(
        column![
            Space::with_height(8),
            container(panel).height(Length::Fill),
            Space::with_height(52),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .padding([0, 10])
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

pub fn connection_color(app: &App) -> Color {
    let t = app.tokens();
    match &app.connection_status {
        ConnectionStatus::NotConfigured => t.faint,
        ConnectionStatus::Unverified => t.amber,
        ConnectionStatus::Testing => t.blue,
        ConnectionStatus::Verified { .. } => t.success,
        ConnectionStatus::Failed { .. } => t.error,
    }
}

pub(crate) fn conversation_item(
    app: &App,
    title: String,
    message_count: u32,
    updated_at: chrono::DateTime<chrono::Utc>,
    id: i64,
    active: bool,
) -> Element<'static, Message> {
    let t = app.tokens();
    let short_title = if title.chars().count() > 40 {
        title.chars().take(39).collect::<String>() + "…"
    } else {
        title
    };
    let meta = format!(
        "{} message{} · {}",
        message_count,
        if message_count == 1 { "" } else { "s" },
        crate::app::format_timestamp(updated_at)
    );
    let select = button(
        column![
            text(short_title)
                .size(12)
                .color(if active { t.accent_soft } else { t.text }),
            text(meta).size(10).color(t.muted),
        ]
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .padding([7, 8])
    .style(button_style(
        t,
        if active {
            ButtonKind::NavActive
        } else {
            ButtonKind::Ghost
        },
    ))
    .on_press(Message::SelectConversation(id));
    let rename = icon_btn(
        "✎",
        ButtonKind::Ghost,
        t,
        Some(Message::RequestRenameConversation(id)),
    );
    let delete = icon_btn(
        "×",
        ButtonKind::Ghost,
        t,
        Some(Message::RequestDeleteConversation(id)),
    );
    row![select, rename, delete]
        .align_y(Alignment::Center)
        .spacing(1)
        .width(Length::Fill)
        .into()
}

pub fn state_color(app: &App, state: larpy_core::state::AssistantState) -> Color {
    let t = app.tokens();
    crate::mascot::state_focus_color(state, &t)
}

pub(crate) fn status_chip<'a>(
    label: impl Into<String>,
    color: Color,
    tokens: Tokens,
) -> Element<'a, Message> {
    badge(label, tokens.text_soft, tokens.surface2, color, tokens)
}
