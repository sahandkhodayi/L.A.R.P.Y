//! Model-requested tools with typed argument validation, strict allowlists,
//! explicit approval for sensitive actions, timeouts and output limits.
//!
//! The model never executes code or shell commands. It can only request a
//! registered tool by name with JSON arguments; application code validates the
//! call and decides whether it is allowed to run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::store::LarpyStore;

pub const MAX_ARGUMENT_BYTES: usize = 32 * 1024;
pub const MAX_CALL_ID_LENGTH: usize = 128;
pub const MAX_TOOL_NAME_LENGTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSensitivity {
    /// Reads local data or computes a result without side effects.
    ReadOnly,
    /// Has side effects or transmits/overwrites data; requires explicit approval.
    Sensitive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgType {
    String {
        min_len: usize,
        max_len: usize,
    },
    Integer {
        min: i64,
        max: i64,
    },
    Boolean,
    StringArray {
        max_items: usize,
        max_item_len: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: ArgType,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub args: Vec<ArgSpec>,
    pub sensitivity: ToolSensitivity,
    pub timeout: Duration,
    pub max_output_bytes: usize,
}

impl ToolDefinition {
    pub fn arg(&self, name: &str) -> Option<&ArgSpec> {
        self.args.iter().find(|spec| spec.name == name)
    }
}

/// Validated, typed view over tool arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolArgs {
    values: BTreeMap<String, Value>,
}

impl ToolArgs {
    pub fn get_str(&self, name: &str) -> Option<&str> {
        self.values.get(name).and_then(Value::as_str)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        self.values.get(name).and_then(Value::as_i64)
    }

    pub fn get_bool(&self, name: &str) -> Option<bool> {
        self.values.get(name).and_then(Value::as_bool)
    }

    pub fn required_str(&self, name: &str) -> Result<&str, ToolError> {
        self.get_str(name).ok_or_else(|| {
            ToolError::InvalidArguments(format!("Missing required argument '{name}'."))
        })
    }
}

/// A model-produced tool call. Arguments are untrusted JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

impl ToolCall {
    pub fn new(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            arguments,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approved,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    UnknownTool(String),
    ToolNotAllowlisted(String),
    ApprovalRequired { call_id: String, tool: String },
    PermissionDenied { call_id: String, tool: String },
    InvalidCall(String),
    InvalidArguments(String),
    Timeout { tool: String, millis: u64 },
    Cancelled,
    Execution(String),
}

impl ToolError {
    /// Stable machine-readable category for UI and tests.
    pub fn category(&self) -> &'static str {
        match self {
            Self::UnknownTool(_) => "unknown_tool",
            Self::ToolNotAllowlisted(_) => "not_allowlisted",
            Self::ApprovalRequired { .. } => "approval_required",
            Self::PermissionDenied { .. } => "permission_denied",
            Self::InvalidCall(_) => "invalid_call",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::Timeout { .. } => "timeout",
            Self::Cancelled => "cancelled",
            Self::Execution(_) => "execution",
        }
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool(name) => write!(f, "Unknown tool '{name}'."),
            Self::ToolNotAllowlisted(name) => {
                write!(f, "Tool '{name}' is not on the application allowlist.")
            }
            Self::ApprovalRequired { tool, .. } => {
                write!(
                    f,
                    "Tool '{tool}' requires explicit user approval before it can run."
                )
            }
            Self::PermissionDenied { tool, .. } => {
                write!(f, "The user denied permission to run tool '{tool}'.")
            }
            Self::InvalidCall(message) => write!(f, "Invalid tool call: {message}"),
            Self::InvalidArguments(message) => write!(f, "Invalid tool arguments: {message}"),
            Self::Timeout { tool, millis } => {
                write!(f, "Tool '{tool}' timed out after {millis} ms.")
            }
            Self::Cancelled => f.write_str("Tool execution was cancelled."),
            Self::Execution(message) => write!(f, "Tool execution failed: {message}"),
        }
    }
}

impl std::error::Error for ToolError {}

#[async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;

    async fn execute(&self, args: ToolArgs, cancel: CancellationToken)
        -> Result<String, ToolError>;
}

/// Application-controlled allowlist and approval gate.
#[derive(Debug, Clone, Default)]
pub struct PermissionPolicy {
    allowed: BTreeSet<String>,
}

impl PermissionPolicy {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn allow(mut self, tool_name: impl Into<String>) -> Self {
        self.allowed.insert(tool_name.into());
        self
    }

    pub fn allow_all(tool_names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut policy = Self::empty();
        for name in tool_names {
            policy.allowed.insert(name.into());
        }
        policy
    }

    pub fn is_allowlisted(&self, tool_name: &str) -> bool {
        self.allowed.contains(tool_name)
    }

    pub fn allowed_tools(&self) -> Vec<&str> {
        self.allowed.iter().map(String::as_str).collect()
    }

    /// Check allowlist and approval requirements for a single call.
    pub fn authorize(
        &self,
        definition: &ToolDefinition,
        call_id: &str,
        approvals: &BTreeMap<String, ApprovalDecision>,
    ) -> Result<(), ToolError> {
        if !self.allowed.contains(definition.name) {
            return Err(ToolError::ToolNotAllowlisted(definition.name.to_string()));
        }
        if definition.sensitivity == ToolSensitivity::ReadOnly {
            return Ok(());
        }
        match approvals.get(call_id) {
            Some(ApprovalDecision::Approved) => Ok(()),
            Some(ApprovalDecision::Denied) => Err(ToolError::PermissionDenied {
                call_id: call_id.to_string(),
                tool: definition.name.to_string(),
            }),
            None => Err(ToolError::ApprovalRequired {
                call_id: call_id.to_string(),
                tool: definition.name.to_string(),
            }),
        }
    }
}

/// Validate untrusted JSON arguments against a tool definition's typed schema.
pub fn validate_arguments(
    definition: &ToolDefinition,
    arguments: &Value,
) -> Result<ToolArgs, ToolError> {
    let encoded_size = serde_json::to_vec(arguments)
        .map(|bytes| bytes.len())
        .unwrap_or(usize::MAX);
    if encoded_size > MAX_ARGUMENT_BYTES {
        return Err(ToolError::InvalidArguments(format!(
            "Arguments exceed the {MAX_ARGUMENT_BYTES}-byte limit."
        )));
    }
    let object = match arguments {
        Value::Null => {
            if definition.args.iter().any(|spec| spec.required) {
                return Err(ToolError::InvalidArguments(
                    "Arguments must be a JSON object.".into(),
                ));
            }
            return Ok(ToolArgs {
                values: BTreeMap::new(),
            });
        }
        Value::Object(object) => object,
        _ => {
            return Err(ToolError::InvalidArguments(
                "Arguments must be a JSON object.".into(),
            ))
        }
    };

    for key in object.keys() {
        if definition.arg(key).is_none() {
            return Err(ToolError::InvalidArguments(format!(
                "Unknown argument '{key}'."
            )));
        }
    }

    let mut values = BTreeMap::new();
    for spec in &definition.args {
        let Some(value) = object.get(spec.name) else {
            if spec.required {
                return Err(ToolError::InvalidArguments(format!(
                    "Missing required argument '{}'.",
                    spec.name
                )));
            }
            continue;
        };
        validate_value(spec, value)?;
        values.insert(spec.name.to_string(), value.clone());
    }
    Ok(ToolArgs { values })
}

fn validate_value(spec: &ArgSpec, value: &Value) -> Result<(), ToolError> {
    let invalid =
        |reason: &str| ToolError::InvalidArguments(format!("Argument '{}' {reason}.", spec.name));
    match &spec.kind {
        ArgType::String { min_len, max_len } => {
            let text = value.as_str().ok_or_else(|| invalid("must be a string"))?;
            let len = text.chars().count();
            if len < *min_len {
                return Err(invalid(&format!("must be at least {min_len} character(s)")));
            }
            if len > *max_len {
                return Err(invalid(&format!("must be at most {max_len} character(s)")));
            }
            if text.chars().any(char::is_control) && spec.name != "question" {
                return Err(invalid("must not contain control characters"));
            }
        }
        ArgType::Integer { min, max } => {
            let number = value
                .as_i64()
                .ok_or_else(|| invalid("must be an integer"))?;
            if number < *min || number > *max {
                return Err(invalid(&format!("must be between {min} and {max}")));
            }
        }
        ArgType::Boolean => {
            value
                .as_bool()
                .ok_or_else(|| invalid("must be a boolean"))?;
        }
        ArgType::StringArray {
            max_items,
            max_item_len,
        } => {
            let items = value
                .as_array()
                .ok_or_else(|| invalid("must be an array of strings"))?;
            if items.len() > *max_items {
                return Err(invalid(&format!("must contain at most {max_items} items")));
            }
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(invalid("must contain only strings"));
                };
                if text.chars().count() > *max_item_len {
                    return Err(invalid(&format!(
                        "items must be at most {max_item_len} characters"
                    )));
                }
                if text.chars().any(char::is_control) {
                    return Err(invalid("items must not contain control characters"));
                }
            }
        }
    }
    Ok(())
}

pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: BTreeMap::new(),
        }
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<(), ToolError> {
        let definition = tool.definition();
        if !is_valid_tool_name(definition.name) {
            return Err(ToolError::InvalidCall(format!(
                "Tool name '{}' must contain only lowercase letters, digits, '_' or '.', and be at most {MAX_TOOL_NAME_LENGTH} characters.",
                definition.name
            )));
        }
        if definition.name.starts_with("shell") || definition.name.starts_with("exec") {
            return Err(ToolError::InvalidCall(
                "Shell/exec tools are not permitted in the initial release.".into(),
            ));
        }
        if self.tools.contains_key(definition.name) {
            return Err(ToolError::InvalidCall(format!(
                "Tool '{}' is already registered.",
                definition.name
            )));
        }
        self.tools.insert(definition.name.to_string(), tool);
        Ok(())
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.values().map(|tool| tool.definition()).collect()
    }

    pub fn definition(&self, name: &str) -> Option<ToolDefinition> {
        self.tools.get(name).map(|tool| tool.definition())
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Validate, authorize and execute one model-requested call.
    pub async fn execute(
        &self,
        call: &ToolCall,
        policy: &PermissionPolicy,
        approvals: &BTreeMap<String, ApprovalDecision>,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        if call.id.trim().is_empty()
            || call.id.chars().count() > MAX_CALL_ID_LENGTH
            || call.id.chars().any(char::is_control)
        {
            return Err(ToolError::InvalidCall(
                "Tool call id must be non-empty, at most 128 characters, and contain no control characters."
                    .into(),
            ));
        }
        if !is_valid_tool_name(&call.name) {
            return Err(ToolError::InvalidCall(
                "Tool name has an invalid format.".into(),
            ));
        }
        let Some(tool) = self.tools.get(&call.name) else {
            return Err(ToolError::UnknownTool(call.name.clone()));
        };
        let definition = tool.definition();
        policy.authorize(&definition, &call.id, approvals)?;
        let args = validate_arguments(&definition, &call.arguments)?;
        if definition.timeout.is_zero() {
            return Err(ToolError::InvalidCall(
                "Tool timeout must be greater than zero.".into(),
            ));
        }
        if definition.max_output_bytes == 0 {
            return Err(ToolError::InvalidCall(
                "Tool output limit must be greater than zero.".into(),
            ));
        }

        let timeout = definition.timeout;
        let timeout_ms = timeout.as_millis().min(u64::MAX as u128) as u64;
        let execution = tokio::select! {
            _ = cancel.cancelled() => return Err(ToolError::Cancelled),
            result = tokio::time::timeout(timeout, tool.execute(args, cancel.clone())) => {
                match result {
                    Ok(result) => result,
                    Err(_) => return Err(ToolError::Timeout {
                        tool: definition.name.to_string(),
                        millis: timeout_ms,
                    }),
                }
            }
        };
        let text = execution?;
        Ok(limit_output(text, definition.max_output_bytes))
    }
}

fn is_valid_tool_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first == '_') || name.len() > MAX_TOOL_NAME_LENGTH {
        return false;
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '.')
}

fn limit_output(mut text: String, max_bytes: usize) -> ToolOutput {
    const SUFFIX: &str = "\n…[output truncated]";
    if text.len() <= max_bytes {
        return ToolOutput {
            text,
            truncated: false,
        };
    }
    let budget = max_bytes.saturating_sub(SUFFIX.len());
    let mut cut = budget.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text.push_str(SUFFIX);
    ToolOutput {
        text,
        truncated: true,
    }
}

/// Read-only tool returning the current local and UTC time.
pub struct CurrentTimeTool;

#[async_trait]
impl Tool for CurrentTimeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "current_time",
            description: "Return the current local time and UTC timestamp.",
            args: Vec::new(),
            sensitivity: ToolSensitivity::ReadOnly,
            timeout: Duration::from_secs(1),
            max_output_bytes: 512,
        }
    }

    async fn execute(
        &self,
        _args: ToolArgs,
        _cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        let now = Utc::now();
        Ok(serde_json::json!({
            "utc": now.to_rfc3339(),
            "local": now.with_timezone(&chrono::Local).to_rfc3339(),
        })
        .to_string())
    }
}

/// Read-only tool searching local conversation titles and messages.
pub struct SearchConversationsTool {
    store: Arc<dyn LarpyStore>,
}

impl SearchConversationsTool {
    pub fn new(store: Arc<dyn LarpyStore>) -> Self {
        Self { store }
    }
}

#[async_trait]
impl Tool for SearchConversationsTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "search_conversations",
            description: "Search saved local conversations by title or message text. Returns conversation ids, titles, message counts and timestamps only.",
            args: vec![
                ArgSpec {
                    name: "query",
                    description: "Case-insensitive text to search for.",
                    kind: ArgType::String {
                        min_len: 1,
                        max_len: 200,
                    },
                    required: true,
                },
                ArgSpec {
                    name: "limit",
                    description: "Maximum number of conversations to return (1-25).",
                    kind: ArgType::Integer { min: 1, max: 25 },
                    required: false,
                },
            ],
            sensitivity: ToolSensitivity::ReadOnly,
            timeout: Duration::from_secs(3),
            max_output_bytes: 8 * 1024,
        }
    }

    async fn execute(
        &self,
        args: ToolArgs,
        cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let query = args.required_str("query")?.to_string();
        let limit = args.get_i64("limit").unwrap_or(10).clamp(1, 25) as usize;
        let store = Arc::clone(&self.store);
        let results =
            tokio::task::spawn_blocking(move || store.search_conversations(&query, limit))
                .await
                .map_err(|error| ToolError::Execution(format!("Search task failed: {error}")))?
                .map_err(|error| ToolError::Execution(error.to_string()))?;
        let items: Vec<Value> = results
            .into_iter()
            .map(|summary| {
                serde_json::json!({
                    "id": summary.conversation.id,
                    "title": summary.conversation.title,
                    "message_count": summary.message_count,
                    "updated_at": summary.conversation.updated_at.to_rfc3339(),
                })
            })
            .collect();
        Ok(serde_json::json!({ "results": items }).to_string())
    }
}

/// Default safe registry with read-only tools only.
pub fn default_registry(store: Arc<dyn LarpyStore>) -> Result<ToolRegistry, ToolError> {
    let mut registry = ToolRegistry::new();
    registry.register(Arc::new(CurrentTimeTool))?;
    registry.register(Arc::new(SearchConversationsTool::new(store)))?;
    Ok(registry)
}

/// Default allowlist for the read-only tools shipped in the initial release.
pub fn default_policy() -> PermissionPolicy {
    PermissionPolicy::allow_all(["current_time", "search_conversations"])
}
