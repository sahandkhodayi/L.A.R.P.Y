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

1. Receive model response.
2. Validate response shape and requested tool name.
3. Check tool allowlist and user permissions.
4. Validate arguments against a strict schema.
5. Request approval when the operation has side effects or exposes private data.
6. Execute with timeout and resource limits.
7. Return a bounded, structured result.
8. Continue the loop only within configured limits.

## Evaluation

Test tool selection and execution separately. Maintain deterministic mocked tests and a small end-to-end smoke test against the configured gateway. Measure task success, tool-call correctness, latency, token usage, and failure modes. Never claim an agent is reliable based on a few successful demos.
