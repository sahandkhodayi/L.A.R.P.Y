//! Native Iced desktop UI for L.A.R.P.Y. No WebView, HTML, CSS or JavaScript.

pub mod app;
pub mod backend;
pub mod markdown;
pub mod mascot;
pub mod theme;
pub mod views;
pub mod widgets;

pub use app::{App, Message};

use larpy_core::preferences::{AppPreferences, MIN_HEIGHT, MIN_WIDTH};
use larpy_core::store::LarpyStore;
use larpy_core::Settings;

fn load_launch_preferences(settings: &Settings) -> AppPreferences {
    larpy_storage::SqliteStore::open(settings.db_path())
        .ok()
        .and_then(|store| store.load_preferences().ok())
        .map(AppPreferences::validated)
        .unwrap_or_default()
}

/// Launch the compact floating desktop companion.
pub fn run(settings: Settings, env: std::collections::HashMap<String, String>) -> iced::Result {
    // Must happen before any window is created so the virtual desktop capture
    // and the region-selection overlay share physical-pixel coordinates.
    larpy_platform::init_desktop_process();

    let initial_preferences = load_launch_preferences(&settings);
    let width = initial_preferences
        .width
        .clamp(MIN_WIDTH, larpy_core::preferences::MAX_WIDTH);
    let height = initial_preferences
        .height
        .clamp(MIN_HEIGHT, larpy_core::preferences::MAX_HEIGHT);

    let position = match (initial_preferences.x, initial_preferences.y) {
        (Some(x), Some(y)) => {
            let (x, y) = larpy_platform::ensure_window_on_screen(x, y, width, height);
            iced::window::Position::Specific(iced::Point::new(x as f32, y as f32))
        }
        _ => iced::window::Position::Centered,
    };
    let level = if initial_preferences.on_top {
        iced::window::Level::AlwaysOnTop
    } else {
        iced::window::Level::Normal
    };

    let icon =
        iced::window::icon::from_file_data(include_bytes!("../../../assets/icon.png"), None).ok();
    let window = iced::window::Settings {
        size: iced::Size::new(width as f32, height as f32),
        min_size: Some(iced::Size::new(MIN_WIDTH as f32, MIN_HEIGHT as f32)),
        position,
        level,
        resizable: true,
        decorations: true,
        icon,
        ..Default::default()
    };
    let launch_prefs = initial_preferences.clone();
    iced::application("L.A.R.P.Y. — Desktop Companion", App::update, App::view)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window)
        .antialiasing(true)
        .run_with(move || App::new_with_preferences(settings, env, launch_prefs))
}
