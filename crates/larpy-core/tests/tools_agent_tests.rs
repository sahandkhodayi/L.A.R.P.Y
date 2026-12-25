//! Tool registry, typed schema validation, permission and orchestration tests.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use larpy_core::memory::MemoryStore;
use larpy_core::models::Role;
use larpy_core::tools::{
    default_policy, default_registry, validate_arguments, ApprovalDecision, ArgSpec, ArgType,
    CurrentTimeTool, PermissionPolicy, SearchConversationsTool, Tool, ToolArgs, ToolCall,
    ToolDefinition, ToolError, ToolRegistry, ToolSensitivity,
};
use larpy_core::AgentOrchestrator;
use larpy_core::LarpyStore;

struct SensitiveTestTool {
    executed: Arc<AtomicBool>,
}

#[async_trait]
impl Tool for SensitiveTestTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "write_note",
            description: "Test-only sensitive tool.",
            args: vec![ArgSpec {
                name: "text",
                description: "Note text.",
                kind: ArgType::String {
                    min_len: 1,
                    max_len: 64,
                },
                required: true,
            }],
            sensitivity: ToolSensitivity::Sensitive,
            timeout: Duration::from_secs(1),
            max_output_bytes: 128,
        }
    }

    async fn execute(
        &self,
        args: ToolArgs,
        _cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        self.executed.store(true, Ordering::SeqCst);
        Ok(format!("saved:{}", args.required_str("text")?))
    }
}

struct SlowTool;

#[async_trait]
impl Tool for SlowTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "slow_tool",
            description: "Sleeps longer than its timeout.",
            args: Vec::new(),
            sensitivity: ToolSensitivity::ReadOnly,
            timeout: Duration::from_millis(25),
            max_output_bytes: 128,
        }
    }

    async fn execute(
        &self,
        _args: ToolArgs,
        _cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        tokio::time::sleep(Duration::from_secs(2)).await;
        Ok("finished".into())
    }
}

struct LargeOutputTool;

#[async_trait]
impl Tool for LargeOutputTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "large_output",
            description: "Returns more output than allowed.",
            args: Vec::new(),
            sensitivity: ToolSensitivity::ReadOnly,
            timeout: Duration::from_secs(1),
            max_output_bytes: 48,
        }
    }

    async fn execute(
        &self,
        _args: ToolArgs,
        _cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        // Multi-byte characters ensure truncation respects UTF-8 boundaries.
        Ok("é".repeat(120))
    }
}

struct ShellLikeTool;

#[async_trait]
impl Tool for ShellLikeTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "shell_exec",
            description: "Must never be registrable.",
            args: Vec::new(),
            sensitivity: ToolSensitivity::Sensitive,
            timeout: Duration::from_secs(1),
            max_output_bytes: 128,
        }
    }

    async fn execute(
        &self,
        _args: ToolArgs,
        _cancel: CancellationToken,
    ) -> Result<String, ToolError> {
        Ok("should not run".into())
    }
}

fn registry_with(tools: Vec<Arc<dyn Tool>>) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for tool in tools {
        registry.register(tool).expect("register tool");
    }
    registry
}

#[tokio::test]
async fn default_registry_only_exposes_safe_read_only_tools() {
    let store: Arc<dyn LarpyStore> = Arc::new(MemoryStore::new());
    let conversation = store.create_conversation("Calculus notes").unwrap();
    store
        .add_message(
            conversation.id,
            Role::User,
            "Explain the derivative of sin(x)",
            None,
        )
        .unwrap();

    let registry = default_registry(Arc::clone(&store)).unwrap();
    let policy = default_policy();
    let names: Vec<_> = registry
        .definitions()
        .into_iter()
        .map(|definition| definition.name)
        .collect();
    assert_eq!(names, vec!["current_time", "search_conversations"]);
    for definition in registry.definitions() {
        assert_eq!(definition.sensitivity, ToolSensitivity::ReadOnly);
        assert!(policy.is_allowlisted(definition.name));
    }

    let approvals = BTreeMap::new();
    let time = registry
        .execute(
            &ToolCall::new("call-1", "current_time", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(!time.truncated);
    let parsed: serde_json::Value = serde_json::from_str(&time.text).unwrap();
    assert!(parsed.get("utc").and_then(|v| v.as_str()).is_some());

    let search = registry
        .execute(
            &ToolCall::new(
                "call-2",
                "search_conversations",
                json!({"query": "derivative", "limit": 5}),
            ),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&search.text).unwrap();
    let results = payload["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["title"], "Calculus notes");
    assert_eq!(results[0]["message_count"], 1);
}

#[tokio::test]
async fn unknown_and_non_allowlisted_tools_are_rejected() {
    let registry = registry_with(vec![Arc::new(CurrentTimeTool)]);
    let empty_policy = PermissionPolicy::empty();
    let approvals = BTreeMap::new();

    let denied = registry
        .execute(
            &ToolCall::new("call-1", "current_time", json!({})),
            &empty_policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(denied, ToolError::ToolNotAllowlisted(_)));
    assert_eq!(denied.category(), "not_allowlisted");

    let policy = default_policy();
    let unknown = registry
        .execute(
            &ToolCall::new("call-2", "not_registered", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(unknown, ToolError::UnknownTool(_)));

    let bad_id = registry
        .execute(
            &ToolCall::new("bad\nid", "current_time", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(bad_id, ToolError::InvalidCall(_)));

    let bad_name = registry
        .execute(
            &ToolCall::new("call-3", "Current-Time", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(bad_name, ToolError::InvalidCall(_)));
}

#[test]
fn argument_validation_rejects_malformed_and_unsafe_input() {
    let definition = SearchConversationsTool::new(Arc::new(MemoryStore::new())).definition();

    let missing = validate_arguments(&definition, &json!({"limit": 5})).unwrap_err();
    assert!(matches!(missing, ToolError::InvalidArguments(_)));

    let extra =
        validate_arguments(&definition, &json!({"query": "x", "shell": "rm -rf"})).unwrap_err();
    assert!(matches!(extra, ToolError::InvalidArguments(_)));

    let wrong_type = validate_arguments(&definition, &json!({"query": 42})).unwrap_err();
    assert!(matches!(wrong_type, ToolError::InvalidArguments(_)));

    let range = validate_arguments(&definition, &json!({"query": "x", "limit": 500})).unwrap_err();
    assert!(matches!(range, ToolError::InvalidArguments(_)));

    let long = validate_arguments(&definition, &json!({"query": "x".repeat(500)})).unwrap_err();
    assert!(matches!(long, ToolError::InvalidArguments(_)));

    let non_object = validate_arguments(&definition, &json!(["query"])).unwrap_err();
    assert!(matches!(non_object, ToolError::InvalidArguments(_)));

    let control = validate_arguments(&definition, &json!({"query": "a\u{0000}b"})).unwrap_err();
    assert!(matches!(control, ToolError::InvalidArguments(_)));

    let valid =
        validate_arguments(&definition, &json!({"query": "derivative", "limit": 5})).unwrap();
    assert_eq!(valid.get_str("query"), Some("derivative"));
    assert_eq!(valid.get_i64("limit"), Some(5));

    let defaults = validate_arguments(&definition, &json!({"query": "derivative"})).unwrap();
    assert_eq!(defaults.get_i64("limit"), None);
}

#[tokio::test]
async fn sensitive_tools_require_explicit_approval_and_denial_blocks_execution() {
    let executed = Arc::new(AtomicBool::new(false));
    let registry = registry_with(vec![Arc::new(SensitiveTestTool {
        executed: Arc::clone(&executed),
    })]);
    let policy = PermissionPolicy::empty().allow("write_note");
    let call = ToolCall::new("call-sensitive", "write_note", json!({"text": "hello"}));

    let missing = registry
        .execute(&call, &policy, &BTreeMap::new(), CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(missing, ToolError::ApprovalRequired { .. }));
    assert!(!executed.load(Ordering::SeqCst));

    let mut denied_approvals = BTreeMap::new();
    denied_approvals.insert("call-sensitive".to_string(), ApprovalDecision::Denied);
    let denied = registry
        .execute(&call, &policy, &denied_approvals, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(denied, ToolError::PermissionDenied { .. }));
    assert!(!executed.load(Ordering::SeqCst));

    // Approval for another call id must not authorize this call.
    let mut wrong_call = BTreeMap::new();
    wrong_call.insert("other-call".to_string(), ApprovalDecision::Approved);
    let wrong = registry
        .execute(&call, &policy, &wrong_call, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(wrong, ToolError::ApprovalRequired { .. }));
    assert!(!executed.load(Ordering::SeqCst));

    let mut approved = BTreeMap::new();
    approved.insert("call-sensitive".to_string(), ApprovalDecision::Approved);
    let output = registry
        .execute(&call, &policy, &approved, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(output.text, "saved:hello");
    assert!(executed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn timeouts_output_limits_and_cancellation_are_enforced() {
    let registry = registry_with(vec![Arc::new(SlowTool), Arc::new(LargeOutputTool)]);
    let policy = PermissionPolicy::allow_all(["slow_tool", "large_output"]);
    let approvals = BTreeMap::new();

    let timeout = registry
        .execute(
            &ToolCall::new("slow", "slow_tool", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(matches!(timeout, ToolError::Timeout { .. }));
    assert_eq!(timeout.category(), "timeout");

    let truncated = registry
        .execute(
            &ToolCall::new("large", "large_output", json!({})),
            &policy,
            &approvals,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(truncated.truncated);
    assert!(truncated.text.len() <= 48);
    assert!(truncated.text.ends_with("[output truncated]"));
    // Truncation must still be valid UTF-8.
    assert!(std::str::from_utf8(truncated.text.as_bytes()).is_ok());

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let result = registry
        .execute(
            &ToolCall::new("cancel", "slow_tool", json!({})),
            &policy,
            &approvals,
            cancelled,
        )
        .await
        .unwrap_err();
    assert_eq!(result, ToolError::Cancelled);
}

#[tokio::test]
async fn shell_like_tools_cannot_be_registered() {
    let mut registry = ToolRegistry::new();
    let error = registry.register(Arc::new(ShellLikeTool)).unwrap_err();
    assert_eq!(error.category(), "invalid_call");
    assert!(registry.is_empty());

    let duplicate = registry.register(Arc::new(CurrentTimeTool));
    assert!(duplicate.is_ok());
    let second = registry.register(Arc::new(CurrentTimeTool)).unwrap_err();
    assert!(matches!(second, ToolError::InvalidCall(_)));
}

#[tokio::test]
async fn orchestrator_bounds_and_orders_tool_calls() {
    let store: Arc<dyn LarpyStore> = Arc::new(MemoryStore::new());
    store.create_conversation("Algebra").unwrap();
    let registry = Arc::new(default_registry(store).unwrap());
    let orchestrator =
        AgentOrchestrator::new(Arc::clone(&registry), default_policy()).with_max_calls(2);

    let calls = vec![
        ToolCall::new("1", "current_time", json!({})),
        ToolCall::new("2", "search_conversations", json!({"query": "algebra"})),
        ToolCall::new("3", "current_time", json!({})),
    ];
    let results = orchestrator
        .dispatch(&calls, &BTreeMap::new(), CancellationToken::new())
        .await;
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].call_id, "1");
    assert!(results[0].outcome.is_ok());
    assert_eq!(results[1].call_id, "2");
    assert!(results[1].outcome.is_ok());
    assert_eq!(results[2].call_id, "3");
    assert!(matches!(results[2].outcome, Err(ToolError::InvalidCall(_))));

    let cancel = CancellationToken::new();
    cancel.cancel();
    let cancelled = orchestrator
        .dispatch(&calls, &BTreeMap::new(), cancel)
        .await;
    assert!(cancelled
        .iter()
        .all(|result| result.outcome == Err(ToolError::Cancelled)));
}

#[tokio::test]
async fn search_results_never_include_message_content_or_secrets() {
    let store: Arc<dyn LarpyStore> = Arc::new(MemoryStore::new());
    let conversation = store.create_conversation("Private chat").unwrap();
    store
        .add_message(conversation.id, Role::User, "my private message body", None)
        .unwrap();
    let tool = SearchConversationsTool::new(Arc::clone(&store));
    let registry = registry_with(vec![Arc::new(tool)]);
    let output = registry
        .execute(
            &ToolCall::new(
                "search",
                "search_conversations",
                json!({"query": "private message"}),
            ),
            &PermissionPolicy::empty().allow("search_conversations"),
            &BTreeMap::new(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(output.text.contains("Private chat"));
    assert!(!output.text.contains("my private message body"));
}
