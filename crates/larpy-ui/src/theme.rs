//! L.A.R.P.Y. visual design tokens, theme presets and shared widget styles.

use iced::theme::Palette;
use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Shadow, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    Midnight,
    Phosphor,
    Amber,
}

impl ThemePreset {
    pub const ALL: [Self; 3] = [Self::Midnight, Self::Phosphor, Self::Amber];

    pub fn key(self) -> &'static str {
        match self {
            Self::Midnight => "midnight",
            Self::Phosphor => "phosphor",
            Self::Amber => "amber",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Phosphor => "Phosphor",
            Self::Amber => "Amber",
        }
    }

    pub fn from_key(value: &str) -> Self {
        match value {
            "phosphor" => Self::Phosphor,
            "amber" => Self::Amber,
            _ => Self::Midnight,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg: Color,
    pub surface0: Color,
    pub surface1: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub surface_hover: Color,
    pub input_bg: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_accent: Color,
    pub text: Color,
    pub text_soft: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_strong: Color,
    pub accent_soft: Color,
    pub accent_dim: Color,
    pub accent_dim_strong: Color,
    pub blue: Color,
    pub blue_dim: Color,
    pub amber: Color,
    pub amber_dim: Color,
    pub success: Color,
    pub success_dim: Color,
    pub error: Color,
    pub error_dim: Color,
    pub user_accent: Color,
    pub user_dim: Color,
    pub code_bg: Color,
}

fn c(hex: u32) -> Color {
    Color::from_rgb8(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn ca(hex: u32, alpha: f32) -> Color {
    let base = c(hex);
    Color::from_rgba(base.r, base.g, base.b, alpha)
}

pub fn tokens(preset: ThemePreset) -> Tokens {
    match preset {
        ThemePreset::Midnight => Tokens {
            bg: c(0x090d12),
            surface0: c(0x0c1117),
            surface1: c(0x101720),
            surface2: c(0x16202b),
            surface3: c(0x1d2a37),
            surface_hover: c(0x22323f),
            input_bg: c(0x0b1118),
            border: ca(0xa9c4d4, 0.09),
            border_strong: ca(0xa9c4d4, 0.18),
            border_accent: ca(0x4fd8c8, 0.42),
            text: c(0xedf4f7),
            text_soft: c(0xbccbd4),
            muted: c(0x8799a6),
            faint: c(0x5d6f7c),
            accent: c(0x4fd8c8),
            accent_strong: c(0x2fc8b8),
            accent_soft: c(0xb2f5ee),
            accent_dim: ca(0x4fd8c8, 0.10),
            accent_dim_strong: ca(0x4fd8c8, 0.19),
            blue: c(0x8db6ff),
            blue_dim: ca(0x8db6ff, 0.12),
            amber: c(0xe8b96b),
            amber_dim: ca(0xe8b96b, 0.12),
            success: c(0x5edb96),
            success_dim: ca(0x5edb96, 0.11),
            error: c(0xf47d8d),
            error_dim: ca(0xf47d8d, 0.12),
            user_accent: c(0x93baff),
            user_dim: ca(0x8db6ff, 0.10),
            code_bg: c(0x070c11),
        },
        ThemePreset::Phosphor => Tokens {
            bg: c(0x040906),
            surface0: c(0x07100a),
            surface1: c(0x0a160e),
            surface2: c(0x0e1e14),
            surface3: c(0x13291b),
            surface_hover: c(0x173222),
            input_bg: c(0x07120b),
            border: ca(0x98ceac, 0.10),
            border_strong: ca(0x98ceac, 0.20),
            border_accent: ca(0x58d68d, 0.40),
            text: c(0xe0f2e6),
            text_soft: c(0xb1d1bd),
            muted: c(0x7ba58e),
            faint: c(0x537461),
            accent: c(0x58d68d),
            accent_strong: c(0x2fb96b),
            accent_soft: c(0xa9f0c5),
            accent_dim: ca(0x58d68d, 0.10),
            accent_dim_strong: ca(0x58d68d, 0.18),
            blue: c(0x86d9a8),
            blue_dim: ca(0x86d9a8, 0.10),
            amber: c(0xe6b566),
            amber_dim: ca(0xe6b566, 0.11),
            success: c(0x57d68d),
            success_dim: ca(0x57d68d, 0.10),
            error: c(0xf2788a),
            error_dim: ca(0xf2788a, 0.11),
            user_accent: c(0x86d9a8),
            user_dim: ca(0x86d9a8, 0.08),
            code_bg: c(0x040b06),
        },
        ThemePreset::Amber => Tokens {
            bg: c(0x0a0704),
            surface0: c(0x100c07),
            surface1: c(0x17110a),
            surface2: c(0x20180f),
            surface3: c(0x2b2014),
            surface_hover: c(0x342718),
            input_bg: c(0x0e0a06),
            border: ca(0xd6be98, 0.10),
            border_strong: ca(0xd6be98, 0.20),
            border_accent: ca(0xe6b566, 0.40),
            text: c(0xf3e8d3),
            text_soft: c(0xd8c5a4),
            muted: c(0xa48e6b),
            faint: c(0x745f43),
            accent: c(0xe6b566),
            accent_strong: c(0xd39d48),
            accent_soft: c(0xf7ddb2),
            accent_dim: ca(0xe6b566, 0.11),
            accent_dim_strong: ca(0xe6b566, 0.20),
            blue: c(0xf2cc86),
            blue_dim: ca(0xf2cc86, 0.10),
            amber: c(0xe6b566),
            amber_dim: ca(0xe6b566, 0.11),
            success: c(0x8fd694),
            success_dim: ca(0x8fd694, 0.10),
            error: c(0xf2788a),
            error_dim: ca(0xf2788a, 0.11),
            user_accent: c(0xf2cc86),
            user_dim: ca(0xf2cc86, 0.08),
            code_bg: c(0x0b0704),
        },
    }
}

pub fn iced_theme(preset: ThemePreset) -> Theme {
    let t = tokens(preset);
    Theme::custom(
        format!("LARPY {}", preset.label()),
        Palette {
            background: t.bg,
            text: t.text,
            primary: t.accent,
            success: t.success,
            danger: t.error,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    NavIdle,
    NavActive,
    ChipIdle,
    ChipActive,
}

pub fn button_style(
    tokens: Tokens,
    kind: ButtonKind,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    move |_theme, status| {
        let disabled = matches!(status, button::Status::Disabled);
        let (background, text_color, border_color) = match kind {
            ButtonKind::Primary => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.accent_strong
                } else {
                    tokens.accent
                },
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.bg
                } else {
                    c(0x04110f)
                },
                tokens.accent,
            ),
            ButtonKind::Secondary => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.surface3
                } else {
                    tokens.surface2
                },
                tokens.text,
                tokens.border_strong,
            ),
            ButtonKind::Ghost => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    ca(0xa4c0d0, 0.08)
                } else {
                    ca(0x000000, 0.0)
                },
                tokens.text_soft,
                ca(0x000000, 0.0),
            ),
            ButtonKind::Danger => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    ca(0xf2788a, 0.20)
                } else {
                    tokens.error_dim
                },
                tokens.error,
                ca(0xf2788a, 0.30),
            ),
            ButtonKind::NavIdle => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.surface2
                } else {
                    ca(0x000000, 0.0)
                },
                tokens.text_soft,
                ca(0x000000, 0.0),
            ),
            ButtonKind::NavActive => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.accent_dim_strong
                } else {
                    tokens.accent_dim
                },
                tokens.accent_soft,
                tokens.border_accent,
            ),
            ButtonKind::ChipIdle => (
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    tokens.surface3
                } else {
                    tokens.surface1
                },
                tokens.text_soft,
                tokens.border,
            ),
            ButtonKind::ChipActive => (
                tokens.accent_dim_strong,
                tokens.accent_soft,
                tokens.border_accent,
            ),
        };
        button::Style {
            background: Some(Background::Color(background)),
            text_color: if disabled { tokens.faint } else { text_color },
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: if disabled {
                    tokens.border
                } else {
                    border_color
                },
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn container_style(
    background: Option<Color>,
    border_color: Option<Color>,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style + 'static {
    move |_theme| container::Style {
        text_color: None,
        background: background.map(Background::Color),
        border: Border {
            radius: radius.into(),
            width: if border_color.is_some() { 1.0 } else { 0.0 },
            color: border_color.unwrap_or(Color::TRANSPARENT),
        },
        shadow: Shadow::default(),
    }
}

pub fn text_input_style(
    tokens: Tokens,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static {
    move |_theme, status| {
        let border_color = match status {
            text_input::Status::Focused => tokens.border_accent,
            text_input::Status::Hovered => tokens.border_strong,
            _ => tokens.border,
        };
        text_input::Style {
            background: Background::Color(tokens.input_bg),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: border_color,
            },
            icon: tokens.muted,
            placeholder: tokens.faint,
            value: tokens.text,
            selection: tokens.accent_dim_strong,
        }
    }
}

pub fn text_editor_style(
    tokens: Tokens,
) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style + 'static {
    move |_theme, status| {
        let border_color = match status {
            text_editor::Status::Focused => tokens.border_accent,
            text_editor::Status::Hovered => tokens.border_strong,
            text_editor::Status::Active => tokens.border,
            text_editor::Status::Disabled => tokens.border,
        };
        text_editor::Style {
            background: Background::Color(tokens.input_bg),
            border: Border {
                radius: 9.0.into(),
                width: 1.0,
                color: border_color,
            },
            icon: tokens.muted,
            placeholder: tokens.faint,
            value: tokens.text,
            selection: tokens.accent_dim_strong,
        }
    }
}

pub fn alpha(color: Color, value: f32) -> Color {
    Color::from_rgba(color.r, color.g, color.b, value)
}
