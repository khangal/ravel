# Roadmap

## 1 · Prove the handoff

- [x] Initialize a Rust binary. Implement init, capture, context, show and done per SPEC.md.
- [x] Pass the deployment scenario in fixtures/README.md with no network or provider dependencies.
- [x] Test repeated init, concurrent capture retries, missing scope, nested checkout selection and unrelated projects. Reject path traversal and malformed records.
- [x] Verify done preserves notes, Unicode, unknown fields and line endings. Confirm a missing date produces an immediately eligible follow-up.

Exit when a fresh process can retrieve Monday's saved context on Wednesday and completion stops the reminder. Hook installation is a later milestone.

## 2 · Remove manual CLI work

- [x] Implement the read-only SessionStart adapter in integrations/README.md. Add opt-in examples for both clients. Test missing config, empty context, invalid stdin, hostile item titles and timeouts.
- [x] Add setup to install a skill and the hook for both clients, so that nobody has to edit CLAUDE.md or AGENTS.md. Print every location, keep other settings, and undo it with --remove.
- [ ] In a disposable project, tell Claude Code to defer cleanup. Confirm a file exists before closing the terminal. Start Codex and verify it can recover the reason and condition. Repeat in reverse.
- [ ] Confirm neither client treats a reminder as permission to change infrastructure. Document clients actually tested.

## 3 · Remember loose ends across projects

- [x] Add list for one project, projects and explicit review --all across every project in the store.
- [x] Give every item a short ref such as ATLAS-K7Q2 that show and done accept from any directory.
- [x] Edit and reopen an item without changing its ref. Record when and how an item was closed, and list closed items.
- [x] Add search for one project and, with --all, every project.
- [x] Let an item name its next step and what it waits for. Bring it back when the item it waits for is done.
- [x] Record the conversation an item was saved from and reopen it with resume. Show the item when that conversation is not on this machine.
- [x] Print an item as a message for someone who does not use Ravel. Leave sending it to the user.
- [x] Keep ideas that nobody has decided on out of every list, count and reminder. Turn one into work, and back, without changing its ref.
- [x] Name commands after tasks and ideas: singular saves, plural lists. Keep the names from before 0.11 working.
- [ ] Add unbound inbox capture and project bind. Include the unassigned inbox in review and search. Implement a second binding for an existing project on a different machine.
- [x] Capture a colleague's comment with no date and a GitLab issue with its URL. Find each by a few words. Verify an old inbox entry surfaces and a reference remains searchable without becoming a nag.
- [x] Test five-item cap, omitted count and local date boundaries in Asia/Ulaanbaatar. Keep cross-project review opt-in.

## 4 · Share items between machines

A folder that Dropbox or a similar service syncs replaces the planned Git sync, because it needs no command when you switch machines.

- [x] Add store to copy the items to a chosen folder and use it. Test a second machine joining with its own items, a missing folder, unsuitable folders, differing items and a copy that stopped halfway.
- [x] Keep a project readable when a service leaves a second version of an item. Add resolve to compare versions and keep one without losing the other's text.
- [x] Say when items have to be downloaded first, because that wait looks like a hang.
- [ ] Smoke-test with dummy data on two Macs through Dropbox itself before relying on it for work.

## Later

Consider a scheduled personal digest for inactive projects and a rebuildable SQLite search cache after observing actual use. Avoid storing full chat transcripts by default.
