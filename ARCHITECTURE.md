# Architecture

## Local path resolution

Load config.toml and expand a leading ~/ relative to the user's home. Bind canonical existing roots. Match the current directory by path components and pick the deepest bound ancestor. Reject two different bindings for the same root. Ignore missing roots with a diagnostic. A project may span several repositories. A project that exists only in the synced store can still be selected with -p.

Only init and explicit binding commands change the registry. If project creation succeeds but binding fails, rerun init to recover. Never register an arbitrary directory from a hook. Keep the data store outside source checkouts.

## Read and write path

Use modules for command parsing, project resolution, record parsing, storage and briefing selection. Inject time and paths. Walk only the selected project's items. The one exception is a follow-up that waits for an item in another project: read that single item, use only whether it is done, and never show anything else from it. Skip temporary files. Reject symlink escapes and unsafe slugs. Preserve body bytes and unknown fields by changing only a validated scalar status line. Reject ambiguous edits.

Serialize CLI writes with a local advisory lock outside the synced tree, including the retry-key check. Create files without overwriting. For updates, compare original bytes before replacing, flush a sibling temporary file and rename atomically. External editors can bypass locks. Report conflicts instead of claiming the change succeeded. Never rewrite a malformed record on read.

## Several machines

Ravel does not sync. It keeps the store in a folder the user chooses, and a service such as Dropbox carries the files. One file per item means that work on different items never collides. The choice is the store setting in config.toml, so it stays local to each machine, like the bindings.

1. Compare before writing. Refuse a folder with unrelated files, one that overlaps a bound checkout or the current store, and one whose projects are incomplete because it is still syncing.
2. Copy only the files the folder lacks, read them back, then save the setting. Never change or remove the old folder. A copy that stopped halfway can be repeated.
3. If a file exists in both with different content, name it and change nothing.
4. When a chosen folder is missing, fail. Creating it would show an empty list as if the work were finished.

A sync service that receives two edits to one item keeps both files and adds its own text to the name of one. Recognize any .md file whose name is an item ID followed by something other than a letter or digit, as long as the item itself exists. This covers Dropbox, iCloud, Syncthing and OneDrive without knowing their wording. Commands keep using the file with the plain name and warn about the other. Only an explicit choice replaces or removes a version, and its output returns the text that was removed.

The write lock is local, so it does not cover another machine. Keep an independent backup. A deleted secret can remain in the service's own file history.
