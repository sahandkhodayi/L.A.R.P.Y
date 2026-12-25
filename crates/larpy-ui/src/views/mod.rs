//! Root layout, navigation, top bar, status chips and banner.

pub mod chat;
pub mod home;
pub mod message;
pub mod modals;
pub mod reader;
pub mod settings;

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, stack, text, Space, TextInput,
};
use iced::{Alignment, Color, Element, Length};

use crate::app::{App, ConnectionStatus, Message, View, SEARCH_INPUT_ID};
use crate::mascot::mascot;
use crate::theme::{button_style, container_style, ButtonKind, Tokens};
use crate::widgets::{badge, bold_font, btn, divider, input, status_dot};

pub fn view(app: &App) -> Element<'_, Message> {
    if let Some(fatal) = &app.fatal_error {
        return fatal_view(app, fatal);
    }
    if !app.bootstrapped {
        return loading_view(app);
    }
    let t = app.tokens();
    let main: Element<'_, Message> = match app.view {
        View::Home => home::view(app),
        View::Chat => chat::view(app),
        View::Reader => reader::view(app),
        View::Settings => settings::view(app),
    };
    let layout: Element<'_, Message> = if app.narrow {
        container(
            column![narrow_bar(app), main]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(container_style(Some(t.bg), None, 0.0))
        .into()
    } else {
        row![sidebar(app), main]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };
    let base = container(layout)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(container_style(Some(t.bg), None, 0.0));
    if let Some(modal) = &app.modal {
        stack(vec![base.into(), modals::view(app, modal)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else if app.reader.file_picker.is_some() {
        stack(vec![base.into(), modals::file_picker_view(app)])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        base.into()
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
            120.0
        ),
        Space::with_height(18),
        text("Starting L.A.R.P.Y.")
            .size(20)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(6),
        text("Opening local storage, Reader and voice services…")
            .size(13)
            .color(t.muted),
    ]
    .align_x(Alignment::Center);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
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
            110.0
        ),
        Space::with_height(14),
        text("L.A.R.P.Y. could not start")
            .size(20)
            .color(t.text)
            .font(bold_font()),
        Space::with_height(8),
        container(text(fatal.to_string()).size(13).color(t.text_soft))
            .padding(12)
            .style(container_style(Some(t.error_dim), Some(t.error), 8.0)),
        Space::with_height(12),
        text("Check LARPY_DB_PATH permissions and disk space, then restart. Run `larpy --doctor` for diagnostics.")
            .size(12)
            .color(t.muted),
    ]
    .align_x(Alignment::Center)
    .max_width(620);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(28)
        .style(container_style(Some(t.bg), None, 0.0))
        .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let brand = row![
        mascot(
            app.assistant_state,
            app.animation_phase,
            app.reduced_motion(),
            t,
            42.0
        ),
        Space::with_width(8),
        column![
            text("L.A.R.P.Y.").size(15).color(t.text).font(bold_font()),
            text("desktop companion").size(10).color(t.muted),
        ],
    ]
    .align_y(Alignment::Center);

    let nav_count = app.conversations.len();
    let nav = column![
        nav_item(app, View::Home, None),
        nav_item(app, View::Chat, Some(nav_count)),
        nav_item(
            app,
            View::Reader,
            (!app.reader.summaries.is_empty()).then_some(app.reader.summaries.len())
        ),
        nav_item(app, View::Settings, None),
    ]
    .spacing(3);

    let new_chat = crate::widgets::small_btn(
        "+ New",
        ButtonKind::Secondary,
        t,
        (!app.streaming).then_some(Message::NewChat),
    );
    let search: TextInput<'_, Message> = input("Search conversations", &app.search_query, t)
        .id(SEARCH_INPUT_ID)
        .size(12)
        .padding([7, 9])
        .on_input(Message::SearchChanged);

    let list: Element<'_, Message> = if app.visible_conversations().is_empty() {
        container(
            text(if app.search_query.trim().is_empty() {
                "No conversations yet. Start chatting from Home or press Ctrl+N."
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
        scrollable(column(items).spacing(4).width(Length::Fill))
            .height(Length::Fill)
            .into()
    };

    let connection = connection_button(app);

    container(
        column![
            brand,
            Space::with_height(14),
            nav,
            Space::with_height(12),
            divider(t),
            Space::with_height(10),
            row![
                text("Conversations").size(10).color(t.muted),
                iced::widget::horizontal_space(),
                new_chat,
            ]
            .align_y(Alignment::Center),
            Space::with_height(7),
            search,
            Space::with_height(8),
            list,
            Space::with_height(8),
            divider(t),
            Space::with_height(8),
            connection,
            Space::with_height(8),
            text(format!(
                "L.A.R.P.Y. {} · local-first",
                app.settings_view
                    .as_ref()
                    .map(|view| view.app_version.as_str())
                    .unwrap_or("0.1.0")
            ))
            .size(10)
            .color(t.faint),
        ]
        .padding([14, 12])
        .height(Length::Fill)
        .width(Length::Fill),
    )
    .width(Length::Fixed(248.0))
    .height(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 0.0))
    .into()
}

fn narrow_bar(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let brand = row![
        mascot(
            app.assistant_state,
            app.animation_phase,
            app.reduced_motion(),
            t,
            34.0
        ),
        Space::with_width(6),
        text("L.A.R.P.Y.").size(14).color(t.text).font(bold_font()),
    ]
    .align_y(Alignment::Center);
    let nav = row![
        nav_pill(app, View::Home),
        nav_pill(app, View::Chat),
        nav_pill(app, View::Reader),
        nav_pill(app, View::Settings),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    container(
        row![brand, iced::widget::horizontal_space(), nav,]
            .align_y(Alignment::Center)
            .padding([8, 12])
            .width(Length::Fill),
    )
    .width(Length::Fill)
    .style(container_style(Some(t.surface0), Some(t.border), 0.0))
    .into()
}

fn nav_pill(app: &App, target: View) -> Element<'_, Message> {
    let t = app.tokens();
    let active = app.view == target;
    button(
        row![
            text(target.glyph())
                .size(12)
                .color(if active { t.accent_soft } else { t.muted }),
            Space::with_width(4),
            text(target.label())
                .size(11)
                .color(if active { t.accent_soft } else { t.text_soft }),
        ]
        .align_y(Alignment::Center),
    )
    .padding([5, 9])
    .style(button_style(
        t,
        if active {
            ButtonKind::ChipActive
        } else {
            ButtonKind::ChipIdle
        },
    ))
    .on_press(Message::Navigate(target))
    .into()
}

fn nav_item(app: &App, target: View, count: Option<usize>) -> Element<'_, Message> {
    let t = app.tokens();
    let active = app.view == target;
    let mut content = row![
        text(target.glyph())
            .size(14)
            .color(if active { t.accent } else { t.muted }),
        Space::with_width(8),
        text(target.label())
            .size(13)
            .color(if active { t.accent_soft } else { t.text_soft })
            .width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if let Some(count) = count {
        content = content.push(text(count.to_string()).size(10).color(if active {
            t.accent_soft
        } else {
            t.muted
        }));
    }
    button(content)
        .width(Length::Fill)
        .padding([7, 9])
        .style(button_style(
            t,
            if active {
                ButtonKind::NavActive
            } else {
                ButtonKind::NavIdle
            },
        ))
        .on_press(Message::Navigate(target))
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

fn connection_button(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let label = app.connection_status.short_label();
    let truncated: String = if label.chars().count() > 30 {
        label.chars().take(29).collect::<String>() + "…"
    } else {
        label
    };
    button(
        row![
            status_dot(connection_color(app), 7.0),
            Space::with_width(7),
            text(truncated).size(11).color(t.text_soft),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([7, 8])
    .style(button_style(t, ButtonKind::NavIdle))
    .on_press(Message::Navigate(View::Settings))
    .into()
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
    let short_title = if title.chars().count() > 34 {
        title.chars().take(33).collect::<String>() + "…"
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
    let rename = crate::widgets::small_btn(
        "✎",
        ButtonKind::Ghost,
        t,
        Some(Message::RequestRenameConversation(id)),
    );
    let delete = crate::widgets::small_btn(
        "×",
        ButtonKind::Ghost,
        t,
        Some(Message::RequestDeleteConversation(id)),
    );
    row![select, rename, delete]
        .align_y(Alignment::Center)
        .spacing(2)
        .width(Length::Fill)
        .into()
}

pub fn view_shell<'a>(
    app: &'a App,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    actions: Element<'a, Message>,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    let t = app.tokens();
    let banner: Element<'a, Message> = match &app.banner {
        Some(banner) => {
            let (bg, border, fg) = match banner.kind {
                crate::app::BannerKind::Info => (t.blue_dim, t.blue, t.text_soft),
                crate::app::BannerKind::Warning => (t.amber_dim, t.amber, t.text_soft),
                crate::app::BannerKind::Error => (t.error_dim, t.error, t.text_soft),
            };
            container(
                row![
                    text(banner.text.clone())
                        .size(12)
                        .color(fg)
                        .width(Length::Fill),
                    crate::widgets::small_btn(
                        "Dismiss",
                        ButtonKind::Ghost,
                        t,
                        Some(Message::DismissBanner)
                    ),
                ]
                .align_y(Alignment::Center)
                .spacing(10),
            )
            .width(Length::Fill)
            .padding([8, 14])
            .style(container_style(Some(bg), Some(border), 0.0))
            .into()
        }
        None => Space::with_height(0).into(),
    };
    column![
        topbar(app, title.into(), subtitle.into(), actions),
        banner,
        content,
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn topbar<'a>(
    app: &'a App,
    title: String,
    subtitle: String,
    actions: Element<'a, Message>,
) -> Element<'a, Message> {
    let t = app.tokens();
    let compact = app.narrow;
    let title_block: Element<'a, Message> = if compact {
        column![text(title).size(15).color(t.text).font(bold_font())].into()
    } else {
        column![
            text(title).size(18).color(t.text).font(bold_font()),
            text(subtitle).size(11).color(t.muted),
        ]
        .into()
    };
    let state = app.assistant_state;
    let state_chip = container(
        row![
            status_dot(state_color(app, state), 7.0),
            Space::with_width(6),
            text(state.label())
                .size(if compact { 10 } else { 11 })
                .color(t.text_soft),
        ]
        .align_y(Alignment::Center),
    )
    .padding(if compact { [4, 6] } else { [5, 9] })
    .style(container_style(Some(t.surface1), Some(t.border), 8.0));

    let mut global = row![]
        .spacing(if compact { 4 } else { 6 })
        .align_y(Alignment::Center);
    global = global.push(actions);
    global = global.push(state_chip);
    if matches!(state, larpy_core::state::AssistantState::Speaking) {
        global = global.push(btn(
            if compact { "Stop" } else { "Stop speaking" },
            ButtonKind::Danger,
            t,
            Some(Message::StopSpeaking),
        ));
    }
    global = global.push(ptt_button(app));
    if app.voice_listening {
        global = global.push(crate::widgets::small_btn(
            "Cancel",
            ButtonKind::Ghost,
            t,
            Some(Message::CancelListening),
        ));
    }

    container(
        row![container(title_block).width(Length::Fill), global]
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(if compact { [8, 12] } else { [12, 18] })
    .width(Length::Fill)
    .style(container_style(Some(t.bg), None, 0.0))
    .into()
}

pub fn state_color(app: &App, state: larpy_core::state::AssistantState) -> Color {
    let t = app.tokens();
    crate::mascot::state_focus_color(state, &t)
}

fn ptt_button(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let listening = app.voice_listening;
    let compact = app.narrow;
    let label = if listening {
        if compact {
            "Listening…"
        } else {
            "Listening… release to send"
        }
    } else if !app.preferences.voice_enabled {
        "Voice off"
    } else if compact {
        "Talk"
    } else {
        "Hold to talk"
    };
    let bg = if listening { t.blue_dim } else { t.surface2 };
    let border = if listening { t.blue } else { t.border_strong };
    let fg = if listening {
        t.accent_soft
    } else {
        t.text_soft
    };
    let content = container(
        row![
            text(if listening { "●" } else { "◉" })
                .size(12)
                .color(if listening { t.blue } else { t.muted }),
            Space::with_width(6),
            text(label).size(if compact { 11 } else { 12 }).color(fg),
        ]
        .align_y(Alignment::Center),
    )
    .padding([6, 10])
    .style(container_style(Some(bg), Some(border), 7.0));
    mouse_area(content)
        .on_press(Message::PushToTalkPressed)
        .on_release(Message::PushToTalkReleased)
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

pub(crate) fn status_chip<'a>(
    label: impl Into<String>,
    color: Color,
    tokens: Tokens,
) -> Element<'a, Message> {
    badge(label, tokens.text_soft, tokens.surface2, color, tokens)
}
