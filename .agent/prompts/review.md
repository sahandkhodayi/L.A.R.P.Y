# Code Review Prompt

Review the proposed changes as a skeptical senior engineer. Do not assume the implementation is correct because tests pass.

Prioritize findings in this order:

1. Security/privacy: secret leakage, unsafe file access, prompt injection, accidental uploads, arbitrary command execution, missing approvals.
2. Correctness: broken flows, incorrect state transitions, streaming bugs, data loss, race conditions, provider incompatibilities.
3. Reliability: timeouts, retries, rate limits, malformed responses, cancellation, resource cleanup.
4. Maintainability: unclear boundaries, duplicated logic, unnecessary abstractions, poor typing.
5. Tests/docs: missing edge cases, misleading claims, setup steps that do not work.

For each finding provide:
- Severity (critical/high/medium/low).
- Exact file and line or symbol.
- Concrete failure scenario.
- Why it matters.
- A specific fix.

Do not report stylistic preferences as bugs. Do not invent issues. If no findings exist, say so and list remaining test gaps.
