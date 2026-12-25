//! Native UI logic tests that do not require a display or windowing backend.

use std::path::Path;

use chrono::{TimeZone, Utc};
use larpy_core::state::{AssistantState, StateMachine};
use larpy_ui::app::{
    category_label, format_timestamp, is_image_path, ConnectionStatus, FilePicker, QuickAction,
    View,
};
use larpy_ui::markdown::{parse_markdown, plain_preview, MdBlock};
use larpy_ui::mascot::{blink_openness, state_focus_color};
use larpy_ui::theme::{tokens, ThemePreset};

#[test]
fn connection_status_labels_are_honest_and_never_claim_verification_early() {
    assert_eq!(
        ConnectionStatus::NotConfigured.short_label(),
        "API key not configured"
    );
    assert_eq!(ConnectionStatus::Unverified.short_label(), "Not verified");
    assert_eq!(ConnectionStatus::Testing.short_label(), "Testing…");
    let verified = ConnectionStatus::Verified {
        model: "m".into(),
        reply: "ok".into(),
        latency_ms: 12,
    };
    assert!(verified.short_label().contains("Verified"));
    let failed = ConnectionStatus::Failed {
        category: "auth".into(),
        message: "bad key".into(),
        retry_after: Some(2.5),
    };
    assert_eq!(failed.short_label(), "Failed · Authentication");
    assert!(failed.detail().contains("Retry after 2.5 seconds"));
    assert!(ConnectionStatus::Unverified
        .detail()
        .contains("never counts as a verified connection"));
}

#[test]
fn provider_error_categories_have_user_facing_labels() {
    assert_eq!(category_label("auth"), "Authentication");
    assert_eq!(category_label("rate_limit"), "Rate limit");
    assert_eq!(category_label("connection"), "Network / timeout");
    assert_eq!(category_label("response"), "Invalid response");
    assert_eq!(category_label("config"), "Configuration");
    assert_eq!(category_label("anything_else"), "Error");
}

#[test]
fn view_navigation_metadata_is_complete() {
    assert_eq!(View::Companion.label(), "Assistant");
    assert_eq!(View::Reader.label(), "Reader");
    assert_eq!(View::Settings.label(), "Settings");
    for view in [View::Companion, View::Reader, View::Settings] {
        assert!(!view.glyph().is_empty());
    }
}

#[test]
fn quick_actions_cover_companion_workflows() {
    let labels: Vec<&str> = QuickAction::ALL
        .iter()
        .map(|action| action.label())
        .collect();
    for expected in [
        "Ask L.A.R.P.Y.",
        "Capture & Read",
        "Math Tutor",
        "Explain",
        "Summarize",
        "Study / Quiz",
    ] {
        assert!(
            labels.contains(&expected),
            "missing {expected:?}: {labels:?}"
        );
    }
    assert_eq!(
        QuickAction::Explain.reader_mode(),
        Some(larpy_core::models::ReaderMode::Explain)
    );
    assert_eq!(
        QuickAction::Summarize.reader_mode(),
        Some(larpy_core::models::ReaderMode::Notes)
    );
    assert_eq!(
        QuickAction::StudyQuiz.reader_mode(),
        Some(larpy_core::models::ReaderMode::Quiz)
    );
    assert_eq!(QuickAction::CaptureRead.reader_mode(), None);
    assert!(QuickAction::Explain.instruction().is_some());
    assert!(QuickAction::CaptureRead.instruction().is_none());
}

#[test]
fn timestamps_format_locally_and_paths_filter_images() {
    let timestamp = Utc.with_ymd_and_hms(2026, 12, 24, 12, 30, 0).unwrap();
    let formatted = format_timestamp(timestamp);
    assert!(formatted.contains("Dec 24"));
    assert!(formatted.contains(':'));
    assert!(is_image_path(Path::new("page.PNG")));
    assert!(is_image_path(Path::new("scan.jpeg")));
    assert!(is_image_path(Path::new("capture.webp")));
    assert!(is_image_path(Path::new("screen.bmp")));
    assert!(!is_image_path(Path::new("notes.txt")));
    assert!(!is_image_path(Path::new("README.md")));
}

#[test]
fn file_picker_lists_only_folders_and_images() {
    let root = std::env::temp_dir().join(format!("larpy-ui-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("page.png"), b"not-a-real-image").unwrap();
    std::fs::write(root.join("notes.txt"), b"text").unwrap();
    std::fs::write(root.join(".hidden.png"), b"hidden").unwrap();

    let picker = FilePicker::load(root.clone());
    assert!(picker.error.is_none());
    let names: Vec<&str> = picker.entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"sub"));
    assert!(names.contains(&"page.png"));
    assert!(!names.contains(&"notes.txt"));
    assert!(!names.contains(&".hidden.png"));
    assert!(picker.entries[0].is_dir);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn markdown_parser_handles_headings_lists_code_math_and_previews() {
    let source = "# Title\n\nHello **world** and `code` and $x^2$.\n\n- first item\n2. second item\n\n```rust\nfn main() {}\n```\n\n> quoted\n\n---";
    let blocks = parse_markdown(source);
    assert!(blocks
        .iter()
        .any(|b| matches!(b, MdBlock::Heading { level: 1, .. })));
    assert!(blocks.iter().any(|b| matches!(b, MdBlock::CodeBlock { language, code } if language == "rust" && code == "fn main() {}")));
    assert!(blocks
        .iter()
        .any(|b| matches!(b, MdBlock::ListItem { marker, .. } if marker == "•")));
    assert!(blocks
        .iter()
        .any(|b| matches!(b, MdBlock::ListItem { marker, .. } if marker == "2.")));
    assert!(blocks.iter().any(|b| matches!(b, MdBlock::Quote(_))));
    assert!(blocks.iter().any(|b| matches!(b, MdBlock::Rule)));
    let paragraph = blocks
        .iter()
        .find_map(|b| match b {
            MdBlock::Paragraph(spans) => Some(spans),
            _ => None,
        })
        .unwrap();
    assert!(paragraph
        .iter()
        .any(|span| span.bold && span.text == "world"));
    assert!(paragraph
        .iter()
        .any(|span| span.code && span.text == "code"));
    assert!(paragraph.iter().any(|span| span.math));

    let preview = plain_preview(source, 40);
    assert!(!preview.is_empty());
    assert!(preview.chars().count() <= 40);
    assert!(!preview.contains("```"));
}

#[test]
fn themes_have_distinct_palettes_and_mascot_states_are_meaningful() {
    let midnight = tokens(ThemePreset::Midnight);
    let phosphor = tokens(ThemePreset::Phosphor);
    let amber = tokens(ThemePreset::Amber);
    assert_ne!(midnight.bg, phosphor.bg);
    assert_ne!(midnight.bg, amber.bg);
    assert_eq!(ThemePreset::from_key("midnight"), ThemePreset::Midnight);
    assert_eq!(ThemePreset::from_key("phosphor"), ThemePreset::Phosphor);
    assert_eq!(ThemePreset::from_key("amber"), ThemePreset::Amber);
    assert_eq!(ThemePreset::from_key("unknown"), ThemePreset::Midnight);

    assert_eq!(
        state_focus_color(AssistantState::Idle, &midnight),
        midnight.accent
    );
    assert_eq!(
        state_focus_color(AssistantState::Error, &midnight),
        midnight.error
    );
    assert_eq!(
        state_focus_color(AssistantState::Listening, &midnight),
        midnight.blue
    );
    assert_eq!(
        state_focus_color(AssistantState::Offline, &midnight),
        midnight.faint
    );
    assert_eq!(blink_openness(0.0, false), 1.0);
    assert_eq!(blink_openness(4.1, true), 1.0);
    assert!(blink_openness(4.1, false) < 1.0);
}

#[test]
fn assistant_state_machine_moves_between_expected_states() {
    let mut machine = StateMachine::new();
    assert_eq!(machine.current(), AssistantState::Idle);
    assert_eq!(machine.begin_thinking(), AssistantState::Thinking);
    assert_eq!(machine.begin_speaking(), AssistantState::Speaking);
    assert_eq!(machine.fail(true), AssistantState::Offline);
    assert_eq!(machine.reset(), AssistantState::Idle);
    assert_eq!(machine.begin_listening(), AssistantState::Listening);
    assert_eq!(machine.fail(false), AssistantState::Error);
    assert_eq!(
        AssistantState::normalize("THINKING"),
        AssistantState::Thinking
    );
    assert_eq!(AssistantState::normalize("unknown"), AssistantState::Idle);
    for state in AssistantState::ALL {
        assert!(!state.label().is_empty());
        assert!(!state.short().is_empty());
        assert!(!state.description().is_empty());
        assert_eq!(AssistantState::normalize(state.key()), state);
    }
}
