//! Agent orchestration over model-requested tool calls.
//!
//! This layer bounds how many tools a single turn may request, delegates
//! validation/authorization to [`ToolRegistry`] and records bounded results for
//! the next model turn. It never executes shell commands or model-written code.

use std::collections::BTreeMap;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::tools::{
    ApprovalDecision, PermissionPolicy, ToolCall, ToolError, ToolOutput, ToolRegistry,
};

pub const DEFAULT_MAX_TOOL_CALLS_PER_TURN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecutionResult {
    pub call_id: String,
    pub tool_name: String,
    pub outcome: Result<ToolOutput, ToolError>,
}

pub struct AgentOrchestrator {
    registry: Arc<ToolRegistry>,
    policy: PermissionPolicy,
    max_calls_per_turn: usize,
}

impl AgentOrchestrator {
    pub fn new(registry: Arc<ToolRegistry>, policy: PermissionPolicy) -> Self {
        Self {
            registry,
            policy,
            max_calls_per_turn: DEFAULT_MAX_TOOL_CALLS_PER_TURN,
        }
    }

    pub fn with_max_calls(mut self, max_calls_per_turn: usize) -> Self {
        self.max_calls_per_turn = max_calls_per_turn.max(1);
        self
    }

    pub fn registry(&self) -> &ToolRegistry {
        &self.registry
    }

    pub fn policy(&self) -> &PermissionPolicy {
        &self.policy
    }

    pub fn max_calls_per_turn(&self) -> usize {
        self.max_calls_per_turn
    }

    /// Execute model-requested calls in order, stopping early when cancelled.
    /// Calls beyond the per-turn limit are rejected without executing.
    pub async fn dispatch(
        &self,
        calls: &[ToolCall],
        approvals: &BTreeMap<String, ApprovalDecision>,
        cancel: CancellationToken,
    ) -> Vec<ToolExecutionResult> {
        let mut results = Vec::with_capacity(calls.len());
        for (index, call) in calls.iter().enumerate() {
            if cancel.is_cancelled() {
                results.push(ToolExecutionResult {
                    call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    outcome: Err(ToolError::Cancelled),
                });
                continue;
            }
            if index >= self.max_calls_per_turn {
                results.push(ToolExecutionResult {
                    call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    outcome: Err(ToolError::InvalidCall(format!(
                        "A turn may request at most {} tool calls.",
                        self.max_calls_per_turn
                    ))),
                });
                continue;
            }
            let outcome = self
                .registry
                .execute(call, &self.policy, approvals, cancel.clone())
                .await;
            results.push(ToolExecutionResult {
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                outcome,
            });
        }
        results
    }
}
