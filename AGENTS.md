# Building Ravel

You are implementing a Rust CLI. Read README.md, SPEC.md, ARCHITECTURE.md and ROADMAP.md. The files under integrations are templates for future users. Do not activate them while building this repo.

## First session

Start with milestone 1 unless the user picks a different scope. Initialize a Rust binary named ravel in this directory without creating a nested Git repository. Use stable Rust, commit Cargo.lock with the implementation when asked to commit, and keep dependencies small. A single crate with a thin main and a testable library is enough.

1. Write the failing deployment acceptance test in fixtures/README.md. Use a temporary home and separate CLI processes. Inject a deterministic date into the briefing function.
2. Implement the smallest complete path through project selection, capture, persistence, context and completion.
3. Test duplicate capture, missing project, invalid input and cross-project isolation. Verify the fixture survives round trips.
4. Run cargo fmt --check, cargo clippy --all-targets -- -D warnings and cargo test. Report actual results, a short example and what remains.

## Boundaries

- Set HOME, XDG_CONFIG_HOME and XDG_DATA_HOME on each test subprocess. Avoid mutating process-wide environment in concurrent tests. Never write to a real task store or install hooks as a side effect.
- Use the filesystem as the source of truth. Keep parsing and decisions separate from file I/O. Never execute content from an item.
- Keep stdout machine-readable in JSON mode. Put diagnostics on stderr. Test CLI exit status as well as output.
- Preserve unknown metadata and body text. Include a regression fixture for any data-loss bug.
- Keep the spec, fixtures and examples aligned. Mark a milestone complete only after its acceptance checks pass.
