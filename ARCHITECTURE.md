# Architecture

## Local path resolution

Load config.toml and expand a leading ~/ relative to the user's home. Bind canonical existing roots. Match the current directory by path components and pick the deepest bound ancestor. Reject two different bindings for the same root. Ignore missing roots with a diagnostic. A project may span several repositories. A project that exists only in the synced store can still be selected with -p.

Only init and explicit binding commands change the registry. If project creation succeeds but binding fails, rerun init to recover. Never register an arbitrary directory from a hook. Keep the data store outside source checkouts. The data and the Rust implementation have separate Git histories.

## Read and write path

Use modules for command parsing, project resolution, record parsing, storage and briefing selection. Inject time and paths. Walk only the selected project's items. Skip temporary files. Reject symlink escapes and unsafe slugs. Preserve body bytes and unknown fields by changing only a validated scalar status line. Reject ambiguous edits.

Serialize CLI writes with a local advisory lock outside the synced tree, including the retry-key check. Create files without overwriting. For updates, compare original bytes before replacing, flush a sibling temporary file and rename atomically. External editors can bypass locks. Report conflicts instead of claiming the change succeeded. Never rewrite a malformed record on read.

## Git synchronization

Milestone 1 only creates files. The user can track the data directory in a separate private repository immediately. The planned sync command uses the installed Git executable with explicit argument arrays. It never runs on session startup.

1. Confirm the worktree root equals the data root. Require a configured upstream. Refuse detached HEAD, unresolved operations, pre-staged changes, unexpected paths or deletions. Check that only expected data files are tracked.
2. Validate records, stage only allowed data paths and commit local changes if any. Never stage config, prompts, transcripts or credentials.
3. Fetch upstream. Fast-forward where possible. For divergence, merge without committing, validate the merged files including duplicate IDs, short references and keys, then finish the merge.
4. Stop on conflicts. Show paths and preserve both histories. Resolve in the data repository, run ravel validate --all, stage the resolutions and finish the merge before retrying. Never force-push or silently discard one side.
5. Push normally. Offline or rejected pushes leave local commits intact. Retry on reconnect. A second machine sees changes only after synchronization on both ends.

Git preserves committed states. Multiple edits between syncs may share one commit. If every transition needs an audit trail later, add explicit immutable events. Keep an independent backup. Removing a secret from the latest file does not erase it from earlier commits.
