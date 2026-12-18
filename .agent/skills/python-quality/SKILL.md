# Skill: Python Quality

Use this skill for all Python implementation and refactoring.

- Follow existing project style; otherwise use PEP 8 and modern typing.
- Prefer small functions and explicit dependencies.
- Use dataclasses or Pydantic models for structured boundaries where appropriate.
- Use pathlib for paths and context managers for resources.
- Use async functions for async I/O; do not block the event loop with synchronous network or long-running work.
- Catch specific exceptions and preserve useful error context.
- Avoid mutable global state.
- Keep configuration centralized and validate it at startup.
- Write tests with pytest; isolate external services and filesystem state with fixtures/temp directories.
- Test edge cases: empty input, malformed input, missing config, permission denial, timeout, cancellation, and persistence failure.
- Run formatting, linting, and type checking if configured. Do not claim checks passed unless they were actually run.
