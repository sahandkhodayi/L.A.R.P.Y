//! Modal dialogs: voice consent, rename, delete confirmation, native file picker.

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

use crate::app::{App, Message, Modal};
use crate::theme::{container_style, ButtonKind};
use crate::widgets::{bold_font, btn, input, modal, small_btn};

pub fn view<'a>(app: &'a App, modal_state: &'a Modal) -> Element<'a, Message> {
    let t = app.tokens();
    match modal_state {
        Modal::VoiceConsent => {
            let body = column![
                text("L.A.R.P.Y. only records while you explicitly hold or toggle push-to-talk. There is no always-listening microphone and no hidden recording.")
                    .size(13)
                    .color(t.text_soft),
                Space::with_height(10),
                bullet("Audio is captured locally only during an active push-to-talk session and is discarded after transcription.", t),
                bullet("Speech recognition runs on this device through the optional local CPU faster-whisper worker. Raw audio is never uploaded to TokenRouter or any cloud API.", t),
                bullet(
                    format!(
                        "The recognized transcript is shown in the conversation. With auto-send currently {}, it is sent to your configured cloud text model as a normal message; otherwise it stays in the composer for review.",
                        if app.preferences.auto_send_voice { "ON" } else { "OFF" }
                    ),
                    t
                ),
                bullet("Text-to-speech uses local OS/system voices when available. You can stop speaking immediately at any time.", t),
                bullet("You can revoke microphone consent at any time in Settings.", t),
                Space::with_height(6),
                text(format!("Selected speech language: {} · Speech engines are replaceable adapters.", app.preferences.stt_language))
                    .size(11)
                    .color(t.muted),
            ]
            .width(Length::Fill);
            let actions = row![
                iced::widget::horizontal_space(),
                btn(
                    "Not now",
                    ButtonKind::Secondary,
                    t,
                    Some(Message::ConsentCancel)
                ),
                btn(
                    "Allow voice input",
                    ButtonKind::Primary,
                    t,
                    Some(Message::ConsentAllow)
                ),
            ]
            .spacing(8);
            modal("Microphone & voice consent", body, actions, t)
        }
        Modal::ConfirmDeleteConversation { id, title } => {
            let body = column![
                text(format!("Delete “{title}”?"))
                    .size(14)
                    .color(t.text)
                    .font(bold_font()),
                Space::with_height(8),
                text("This permanently removes the conversation and its messages from local SQLite. Linked Reader pages stay saved locally. This cannot be undone.")
                    .size(12)
                    .color(t.text_soft),
            ]
            .width(Length::Fill);
            let actions = row![
                iced::widget::horizontal_space(),
                btn(
                    "Cancel",
                    ButtonKind::Secondary,
                    t,
                    Some(Message::CloseModal)
                ),
                btn(
                    "Delete conversation",
                    ButtonKind::Danger,
                    t,
                    Some(Message::ConfirmDeleteConversation)
                ),
            ]
            .spacing(8);
            let _ = id;
            modal("Delete conversation", body, actions, t)
        }
        Modal::ConfirmDeleteExtraction { id, label } => {
            let body = column![
                text(format!("Delete saved page “{label}”?"))
                    .size(14)
                    .color(t.text)
                    .font(bold_font()),
                Space::with_height(8),
                text("This removes the saved OCR text, blocks, warnings and linked local image from L.A.R.P.Y. This cannot be undone.")
                    .size(12)
                    .color(t.text_soft),
            ]
            .width(Length::Fill);
            let actions = row![
                iced::widget::horizontal_space(),
                btn(
                    "Cancel",
                    ButtonKind::Secondary,
                    t,
                    Some(Message::CloseModal)
                ),
                btn(
                    "Delete page",
                    ButtonKind::Danger,
                    t,
                    Some(Message::ConfirmDeleteExtraction)
                ),
            ]
            .spacing(8);
            let _ = id;
            modal("Delete saved page", body, actions, t)
        }
        Modal::RenameConversation { id, title } => {
            let body = column![
                text("Choose a short descriptive title (up to 80 characters).")
                    .size(12)
                    .color(t.text_soft),
                Space::with_height(8),
                input("Conversation title", title, t)
                    .on_input(Message::RenameTitleChanged)
                    .on_submit(Message::ConfirmRename),
            ]
            .width(Length::Fill);
            let actions = row![
                iced::widget::horizontal_space(),
                btn(
                    "Cancel",
                    ButtonKind::Secondary,
                    t,
                    Some(Message::CloseModal)
                ),
                btn(
                    "Save title",
                    ButtonKind::Primary,
                    t,
                    Some(Message::ConfirmRename)
                ),
            ]
            .spacing(8);
            let _ = id;
            modal("Rename conversation", body, actions, t)
        }
    }
}

fn bullet<'a>(text_value: impl Into<String>, t: crate::theme::Tokens) -> Element<'a, Message> {
    row![
        text("•").size(12).color(t.accent),
        Space::with_width(8),
        text(text_value.into())
            .size(12)
            .color(t.text_soft)
            .width(Length::Fill),
    ]
    .align_y(Alignment::Start)
    .width(Length::Fill)
    .into()
}

pub fn file_picker_view(app: &App) -> Element<'_, Message> {
    let t = app.tokens();
    let Some(picker) = app.reader.file_picker.as_ref() else {
        return Space::with_height(0).into();
    };
    let path_row = row![
        input(
            "Folder path (supports ~ and WSL paths)",
            &picker.path_input,
            t
        )
        .on_input(Message::FilePickerPathChanged)
        .on_submit(Message::FilePickerGo),
        Space::with_width(6),
        btn("Go", ButtonKind::Secondary, t, Some(Message::FilePickerGo)),
        btn("Up", ButtonKind::Ghost, t, Some(Message::FilePickerUp)),
    ]
    .align_y(Alignment::Center);

    let mut entries = column![].spacing(2);
    if picker.entries.is_empty() {
        entries = entries.push(
            text("No folders or supported images in this folder. Use Up or type another path.")
                .size(12)
                .color(t.muted),
        );
    } else {
        for entry in &picker.entries {
            let label = if entry.is_dir {
                format!("▸  {}/", entry.name)
            } else {
                format!("·  {}", entry.name)
            };
            let path = entry.path.clone();
            entries = entries.push(
                iced::widget::button(text(label).size(12).color(if entry.is_dir {
                    t.text
                } else {
                    t.text_soft
                }))
                .width(Length::Fill)
                .padding([5, 8])
                .style(crate::theme::button_style(t, ButtonKind::Ghost))
                .on_press(Message::FilePickerChoose(path)),
            );
        }
    }

    let error: Element<'_, Message> = match &picker.error {
        Some(error) => container(text(error.clone()).size(11).color(t.error))
            .padding([5, 8])
            .width(Length::Fill)
            .style(container_style(Some(t.error_dim), Some(t.error), 7.0))
            .into(),
        None => Space::with_height(0).into(),
    };

    let typed_path = larpy_core::config::expand_tilde(picker.path_input.trim());
    let body = column![
        text("Browse local images (PNG, JPEG, WEBP, BMP). Importing stores a private local copy for preview; nothing is uploaded.")
            .size(11)
            .color(t.muted),
        Space::with_height(8),
        path_row,
        Space::with_height(6),
        error,
        Space::with_height(6),
        container(scrollable(entries).height(Length::Fixed(240.0)))
            .padding(6)
            .width(Length::Fill)
            .style(container_style(Some(t.surface0), Some(t.border), 8.0)),
    ]
    .width(Length::Fill);

    let actions = row![
        text(format!("Current folder: {}", picker.dir.display()))
            .size(10)
            .color(t.faint)
            .width(Length::Fill),
        small_btn(
            "Cancel",
            ButtonKind::Secondary,
            t,
            Some(Message::FilePickerCancel)
        ),
        btn(
            "Open path",
            ButtonKind::Primary,
            t,
            Some(Message::FilePickerChoose(typed_path))
        ),
    ]
    .align_y(Alignment::Center)
    .spacing(8);

    modal("Import image", body, actions, t)
}
