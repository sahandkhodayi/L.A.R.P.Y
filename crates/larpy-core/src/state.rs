//! L.A.R.P.Y. companion character state.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssistantState {
    #[default]
    Idle,
    Listening,
    Thinking,
    Speaking,
    Working,
    Error,
    Offline,
}

impl AssistantState {
    pub const ALL: [Self; 7] = [
        Self::Idle,
        Self::Listening,
        Self::Thinking,
        Self::Speaking,
        Self::Working,
        Self::Error,
        Self::Offline,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Listening => "listening",
            Self::Thinking => "thinking",
            Self::Speaking => "speaking",
            Self::Working => "working",
            Self::Error => "error",
            Self::Offline => "offline",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Listening => "Listening",
            Self::Thinking => "Thinking",
            Self::Speaking => "Speaking",
            Self::Working => "Working",
            Self::Error => "Needs attention",
            Self::Offline => "Offline",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Idle => "Calm and ready",
            Self::Listening => "Listening to you",
            Self::Thinking => "Processing your request",
            Self::Speaking => "Reading aloud",
            Self::Working => "Working on a task",
            Self::Error => "Something needs attention",
            Self::Offline => "Model or backend unavailable",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Idle => "L.A.R.P.Y. is calm and ready when you are.",
            Self::Listening => "Microphone is active only while you are speaking.",
            Self::Thinking => "Working through your request with the configured model.",
            Self::Speaking => "Reading the reply aloud through your local speech engine.",
            Self::Working => "Capturing, reading, or processing locally.",
            Self::Error => {
                "The last action did not complete. Details are shown in the workspace."
            }
            Self::Offline => "L.A.R.P.Y. cannot reach the provider right now.",
        }
    }

    pub fn normalize(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "listening" => Self::Listening,
            "thinking" => Self::Thinking,
            "speaking" => Self::Speaking,
            "working" => Self::Working,
            "error" => Self::Error,
            "offline" => Self::Offline,
            _ => Self::Idle,
        }
    }
}

/// Explicit, mostly-linear state machine with priorities for overlapping work.
#[derive(Debug, Clone, Default)]
pub struct StateMachine {
    current: AssistantState,
}

impl StateMachine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> AssistantState {
        self.current
    }

    pub fn transition(&mut self, next: AssistantState) -> AssistantState {
        self.current = next;
        next
    }

    pub fn begin_listening(&mut self) -> AssistantState {
        self.transition(AssistantState::Listening)
    }

    pub fn begin_thinking(&mut self) -> AssistantState {
        self.transition(AssistantState::Thinking)
    }

    pub fn begin_working(&mut self) -> AssistantState {
        self.transition(AssistantState::Working)
    }

    pub fn begin_speaking(&mut self) -> AssistantState {
        self.transition(AssistantState::Speaking)
    }

    pub fn fail(&mut self, offline: bool) -> AssistantState {
        self.transition(if offline {
            AssistantState::Offline
        } else {
            AssistantState::Error
        })
    }

    pub fn reset(&mut self) -> AssistantState {
        self.transition(AssistantState::Idle)
    }
}
