# L.A.R.P.Y. — Instructions for Coding Agents

You are working in the L.A.R.P.Y. repository, a Windows-first, lightweight terminal personal assistant powered by cloud LLM APIs.

## Product constraints

- Cloud inference only. Do not require a local model, CUDA, or a capable GPU.
- No voice in the initial releases.
- The user explicitly initiates screen capture. Always preview a capture and obtain confirmation before uploading it to an external API.
- Notes and conversation history are stored locally unless the user explicitly requests otherwise.
- The model requests tools; application code validates and executes them. Never execute arbitrary model-generated code or shell commands.
- API providers and model identifiers must be configurable. Never assume a provider from a model name.

## Working protocol

1. Inspect the repository, current branch, working tree, existing conventions, and tests before editing.
2. Read `.agent/PROJECT_CONTEXT.md` and the relevant skill files.
3. State a concise plan for non-trivial work, then implement it; do not stop at planning.
4. Prefer small, typed, testable modules and explicit interfaces.
5. Add or update tests for behavior changes. Mock external APIs; tests must not require paid API calls.
6. Run relevant tests, formatting, linting, and type checks available in the project.
7. Review your own diff for security, regressions, accidental scope expansion, and secrets.
8. Report changed files, commands run, actual results, limitations, and follow-up work.

## Engineering rules

- Python 3.11+ unless the project explicitly establishes another version.
- Keep UI, provider adapters, agent orchestration, tools, persistence, and configuration separated.
- Use async I/O for network calls and streaming where practical.
- Validate all model-produced tool arguments with typed schemas.
- Enforce tool allowlists, timeouts, output limits, and explicit approval for sensitive actions.
- Handle provider-specific incompatibilities in adapters, not throughout the application.
- Do not add a framework or dependency without explaining why it is needed.

## Git and user data

- Never overwrite uncommitted user changes.
- Never commit or push unless explicitly authorized.
- Never read unrelated personal files.
- Never upload files, screen contents, repository contents, or notes without a task-specific user request and required confirmation.
