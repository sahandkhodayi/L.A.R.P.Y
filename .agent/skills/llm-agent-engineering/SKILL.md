# Skill: LLM and Agent Engineering

Use this skill when implementing model clients, tool calling, agent loops, context handling, or memory.

## Core principles

- Treat the LLM as an untrusted planner, not an authority or an execution environment.
- Separate model requests, tool validation, tool execution, and result serialization.
- Use explicit message/state models; do not rely on fragile string parsing.
- Bound agent iterations, tool calls, input size, output size, and wall-clock time.
- Detect malformed tool calls and handle unknown tools safely.
- Preserve tool-call IDs and provider-required message ordering.
- Support cancellation and avoid duplicate side effects on retries.
- Keep a provider-neutral internal interface; translate provider-specific fields in adapters.
- Log structured metadata, never credentials or sensitive prompt payloads by default.

## Tool execution lifecycle

1. Receive model response (`ToolCall` with untrusted JSON arguments).
2. Validate response shape and requested tool name (safe name format; reject unknown names; reject shell/exec tools in the initial release).
3. Check tool allowlist via `PermissionPolicy`.
4. Validate arguments against the tool's typed `ArgSpec` schema (required/unknown fields, types, ranges, lengths, argument size cap).
5. Request explicit per-call approval for `Sensitive` tools; `ReadOnly` tools may run when allowlisted, sensitive calls without an approval/with denial must never execute.
6. Execute with timeout, cancellation, and output limits; never run arbitrary model-written code or shell strings.
7. Return a bounded, structured result.
8. Continue the loop only within configured limits (`AgentOrchestrator` max calls per turn).

## Evaluation

Test tool selection and execution separately. Maintain deterministic mocked tests and a small opt-in end-to-end smoke test against the configured gateway (`larpy --check-connection` / `--check-streaming`). Measure task success, tool-call correctness, latency, token usage, and failure modes. Never claim an agent is reliable based on a few successful demos.
