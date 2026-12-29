# Roadmap

## 1 · Prove the handoff

- [x] Initialize a Rust binary. Implement init, capture, context, show and done per SPEC.md.
- [x] Pass the deployment scenario in fixtures/README.md with no network or provider dependencies.
- [x] Test repeated init, concurrent capture retries, missing scope, nested checkout selection and unrelated projects. Reject path traversal and malformed records.
- [x] Verify done preserves notes, Unicode, unknown fields and line endings. Confirm a missing date produces an immediately eligible follow-up.

Exit when a fresh process can retrieve Monday's saved context on Wednesday and completion stops the reminder. Hook installation is a later milestone.

## 2 · Remove manual CLI work

- [x] Implement the read-only SessionStart adapter in integrations/README.md. Add opt-in examples for both clients. Test missing config, empty context, invalid stdin, hostile item titles and timeouts.
- [ ] In a disposable project, tell Claude Code to defer cleanup. Confirm a file exists before closing the terminal. Start Codex and verify it can recover the reason and condition. Repeat in reverse.
- [ ] Confirm neither client treats a reminder as permission to change infrastructure. Document clients actually tested.

## 3 · Remember loose ends across projects

- [x] Add list for one project, projects and explicit review --all across every project in the store.
- [x] Give every item a short ref such as ATLAS-K7Q2 that show and done accept from any directory.
- [x] Edit and reopen an item without changing its ref. Record when and how an item was closed, and list closed items.
- [ ] Add unbound inbox capture, project bind and search. Include the unassigned inbox in review. Implement a second binding for an existing project on a different machine.
- [ ] Capture a colleague's comment with no date and a GitLab issue with its URL. Find each by a few words. Verify an old inbox entry surfaces and a reference remains searchable without becoming a nag.
- [x] Test five-item cap, omitted count and local date boundaries in Asia/Ulaanbaatar. Keep cross-project review opt-in.

## 4 · Share items between machines

A folder that Dropbox or a similar service syncs replaces the planned Git sync, because it needs no command when you switch machines.

- [x] Add store to copy the items to a chosen folder and use it. Test a second machine joining with its own items, a missing folder, unsuitable folders, differing items and a copy that stopped halfway.
- [x] Keep a project readable when a service leaves a second version of an item. Add resolve to compare versions and keep one without losing the other's text.
- [ ] Smoke-test with dummy data on two Macs through Dropbox itself before relying on it for work.

## Later

Consider a scheduled personal digest for inactive projects and a rebuildable SQLite search cache after observing actual use. Avoid storing full chat transcripts by default.
