//! Reusable visual components for the native desktop UI.

use iced::widget::text_input as text_input_widget;
use iced::widget::{button, container, text, Space, Text, TextInput};
use iced::{Alignment, Background, Border, Color, Element, Length, Theme};

use crate::app::Message;
use crate::theme::{button_style, container_style, text_input_style, ButtonKind, Tokens};

pub fn eyebrow<'a>(label: impl Into<String>, tokens: Tokens) -> Text<'a> {
    text(label.into()).size(10).color(tokens.muted)
}

pub fn panel<'a>(content: impl Into<Element<'a, Message>>, tokens: Tokens) -> Element<'a, Message> {
    container(content)
        .padding(16)
        .width(Length::Fill)
        .style(container_style(
            Some(tokens.surface1),
            Some(tokens.border),
            10.0,
        ))
        .into()
}

pub fn card<'a>(content: impl Into<Element<'a, Message>>, tokens: Tokens) -> Element<'a, Message> {
    container(content)
        .padding(14)
        .width(Length::Fill)
        .style(container_style(
            Some(tokens.surface2),
            Some(tokens.border),
            9.0,
        ))
        .into()
}

pub fn btn<'a>(
    label: impl Into<String>,
    kind: ButtonKind,
    tokens: Tokens,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    btn_sized(label, kind, tokens, on_press, 13, [6, 11])
}

pub fn small_btn<'a>(
    label: impl Into<String>,
    kind: ButtonKind,
    tokens: Tokens,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    btn_sized(label, kind, tokens, on_press, 11, [4, 8])
}

fn btn_sized<'a>(
    label: impl Into<String>,
    kind: ButtonKind,
    tokens: Tokens,
    on_press: Option<Message>,
    font_size: u16,
    padding: [u16; 2],
) -> Element<'a, Message> {
    button(text(label.into()).size(font_size))
        .padding(padding)
        .style(button_style(tokens, kind))
        .on_press_maybe(on_press)
        .clip(true)
        .into()
}

pub fn badge<'a>(
    label: impl Into<String>,
    fg: Color,
    bg: Color,
    border: Color,
    tokens: Tokens,
) -> Element<'a, Message> {
    let _ = tokens;
    container(text(label.into()).size(10).color(fg))
        .padding([2, 7])
        .style(move |_theme: &Theme| container::Style {
            text_color: Some(fg),
            background: Some(Background::Color(bg)),
            border: Border {
                radius: 9.0.into(),
                width: 1.0,
                color: border,
            },
            shadow: Default::default(),
        })
        .into()
}

pub fn status_dot(color: Color, size: f32) -> Element<'static, Message> {
    container(Space::new(Length::Fixed(size), Length::Fixed(size)))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme: &Theme| container::Style {
            text_color: None,
            background: Some(Background::Color(color)),
            border: Border {
                radius: (size / 2.0).into(),
                ..Border::default()
            },
            shadow: Default::default(),
        })
        .into()
}

pub fn divider<'a>(tokens: Tokens) -> Element<'a, Message> {
    container(Space::new(Length::Fill, Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(container_style(Some(tokens.border), None, 0.0))
        .into()
}

pub fn input<'a>(placeholder: &'a str, value: &'a str, tokens: Tokens) -> TextInput<'a, Message> {
    text_input_widget(placeholder, value)
        .padding([8, 10])
        .size(13)
        .width(Length::Fill)
        .style(text_input_style(tokens))
}

pub fn modal<'a>(
    title: &'a str,
    body: impl Into<Element<'a, Message>>,
    actions: impl Into<Element<'a, Message>>,
    tokens: Tokens,
) -> Element<'a, Message> {
    let card = container(
        iced::widget::column![
            text(title).size(18).color(tokens.text),
            Space::with_height(12),
            body.into(),
            Space::with_height(18),
            actions.into(),
        ]
        .width(Length::Fill),
    )
    .padding(22)
    .width(Length::Fixed(560.0))
    .style(container_style(
        Some(tokens.surface1),
        Some(tokens.border_strong),
        12.0,
    ));
    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(container_style(
            Some(Color::from_rgba(0.0, 0.0, 0.0, 0.62)),
            None,
            0.0,
        ))
        .into()
}

pub fn bold_font() -> iced::Font {
    iced::Font {
        weight: iced::font::Weight::Bold,
        ..iced::Font::DEFAULT
    }
}

pub fn muted_text<'a>(value: impl Into<String>, tokens: Tokens, size: u16) -> Text<'a> {
    text(value.into()).size(size).color(tokens.muted)
}

pub fn hint_row<'a>(
    left: impl Into<String>,
    right: impl Into<String>,
    tokens: Tokens,
) -> Element<'a, Message> {
    iced::widget::row![
        text(left.into())
            .size(12)
            .color(tokens.muted)
            .width(Length::Fill),
        text(right.into()).size(12).color(tokens.text_soft),
    ]
    .align_y(Alignment::Center)
    .into()
}
