//! Native Iced desktop UI for L.A.R.P.Y. No WebView, HTML, CSS or JavaScript.

pub mod app;
pub mod backend;
pub mod markdown;
pub mod mascot;
pub mod theme;
pub mod views;
pub mod widgets;

pub use app::{App, Message};

use larpy_core::Settings;

/// Launch the native desktop application.
pub fn run(settings: Settings, env: std::collections::HashMap<String, String>) -> iced::Result {
    let icon =
        iced::window::icon::from_file_data(include_bytes!("../../../assets/icon.png"), None).ok();
    let window = iced::window::Settings {
        size: iced::Size::new(1180.0, 800.0),
        min_size: Some(iced::Size::new(680.0, 540.0)),
        icon,
        ..Default::default()
    };
    iced::application("L.A.R.P.Y. — Personal AI Companion", App::update, App::view)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window)
        .antialiasing(true)
        .run_with(move || App::new(settings, env))
}
