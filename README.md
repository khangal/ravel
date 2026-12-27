# Ravel

Remember the work you defer during a coding session. Bring it back when you return to the project, even if you switch agents or machines.

**Planning repository** · The files define the intended behavior. The Rust binary and integrations still need to be built.

## The first workflow

| When | What happens |
| --- | --- |
| Monday, after a deploy | You tell Claude Code, “Keep blue for rollback. In two days check the error rate before removing it.” |
| Same turn | Claude saves one follow-up, including the rollback reason and verification step, and confirms the date. You can close the session immediately. |
| Tuesday | The follow-up stays out of the briefing. It remains searchable. |
| Wednesday or your next visit | Codex opens the same project and says, “Blue is still the rollback target. Check the error rate before deciding whether to remove it.” |
| After verification | You decide what to do. Ravel stores the outcome so the reminder stops appearing. |

If you never open a session, there is no notification. A later opt-in cross-project review can surface work from projects you haven't visited.

## Start development

Open this folder in Codex or Claude Code. Use this prompt for the first session.

> Read AGENTS.md and implement milestone 1 from ROADMAP.md. Start with the deployment fixture. Demonstrate capture and recall from two separate processes in a temporary home. Leave my real config, Git remotes and agent settings untouched.

- [SPEC.md](SPEC.md) defines commands, storage and the briefing.
- [ARCHITECTURE.md](ARCHITECTURE.md) covers local writes, project discovery and sync.
- [ROADMAP.md](ROADMAP.md) lists acceptance tests in implementation order.
- [integrations/README.md](integrations/README.md) explains the agent handoff.
- [fixtures/README.md](fixtures/README.md) gives a reproducible test scenario.

## Design choices

Keep one Markdown file per item in a separate private Git store. Keep machine-specific checkout paths in local config. Give agents a narrow JSON interface. Postpone SQLite until search performance warrants a rebuildable index. No hosted service, embedded model or daemon is needed.
