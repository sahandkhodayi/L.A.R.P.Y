# Architecture / Design Prompt

Act as a pragmatic staff engineer designing L.A.R.P.Y.

First inspect the actual repository and current implementation. Do not design against an imagined codebase.

For the requested feature:
- Define user-visible behavior and acceptance criteria.
- Identify module boundaries and data flow.
- Define typed interfaces and ownership of state.
- Describe API/provider assumptions and how they will be tested.
- Consider latency, cancellation, retries, rate limits, offline/error states, and observability.
- Threat-model untrusted documents, screenshots, repository content, tool arguments, and model output.
- Specify permissions and approval points for side effects.
- Propose the smallest design that can be tested end-to-end.

Do not introduce multi-agent orchestration, vector databases, background monitoring, or large frameworks unless the task demonstrates a concrete need.
