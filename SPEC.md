# Ravel v1 contract

## Capture immediately

The user names Ravel, as in “remember this in ravel”, and the agent turns the request into fields. Ravel accepts explicit fields and persists them locally before acknowledging success. Saving a task grants no permission to perform it. Date-only reminders use the current machine's local calendar. A reminder is the earliest day to bring something up. It is neither a deadline nor proof that a condition has passed.

### Intended calls from an agent

Run init once from the checkout. The remaining calls are the agent's responsibility.

```sh
ravel init atlas
ravel capture --json <<'JSON'
{
  "kind": "task",
  "title": "Review blue deployment before removal",
  "body": "Blue is the rollback target. Check green error rates before deciding whether to remove blue.",
  "review_on": "2026-12-30",
  "key": "atlas-rollout-42-blue"
}
JSON
ravel due --json
```

Use JSON on stdin for arbitrary text. Pass titles, URLs and notes as data without interpolating them into shell commands. Use one record for each independently completable action. If a date is uncertain, name the condition in waiting_on and leave review_on absent. Never invent a timestamp, issue URL or deployment ID.

## Files

Use absolute XDG_CONFIG_HOME and XDG_DATA_HOME when set. Fallbacks on macOS and Linux follow.

| Location | Contents |
| --- | --- |
| ~/.config/ravel/config.toml | Local bindings and the store setting, never synced |
| ~/.config/ravel/ravel.lock | Local write lock, never synced |
| ~/.local/share/ravel/projects/<slug>/project.toml | Project identity |
| ~/.local/share/ravel/projects/<slug>/items/<uuid>.md | Items of every kind and state |
| ~/.local/share/ravel/inbox/<uuid>.md | Unassigned captures, introduced in milestone 3 |

The optional store setting in config.toml replaces ~/.local/share/ravel with another folder. It must be absolute or start with ~/.

Use immutable lowercase slugs matching [a-z0-9][a-z0-9_-]* in v1. A slug identifies the same project across machines. A checkout path never appears in a synced record. Use canonical lowercase UUIDv7 for item IDs. See fixtures for exact serialization.

## Short references

Every item has a ref such as ATLAS-K7Q2: the project slug in uppercase, a hyphen and a four-character code. The code is the last 20 bits of the item ID in Crockford base 32, which leaves out I, L, O and U. It is derived, never stored, so existing files need no change and every machine shows the same ref.

Show, edit, done and reopen accept a ref, the code alone, or a full ID. Ignore case, read O as 0, and I or L as 1. A ref names its project, so it works from any directory. Fail if -p names a different project. The code alone and a full ID are looked up in the current project or the one given with -p.

Capture never creates an ID whose code is already used in the project. Two machines can still do so before a sync. A ref that matches several items is an error that lists their full IDs and changes nothing.

## Item files

An item starts with UTF-8 YAML front matter delimited by lines containing three hyphens. Required fields are version (1), id, kind, status and created (quoted UTC RFC 3339). Optional fields are next, waiting_on, review_on (quoted YYYY-MM-DD), key, source_url, session, completed (quoted UTC RFC 3339) and outcome. Require the first nonblank body line to be a single nonempty H1 used as the title. The remaining Markdown holds context and conditions. Write LF and accept CRLF. Always write dates quoted. Accept unquoted dates on read so a hand edit does not break the project.

| Kind | Purpose | Example |
| --- | --- | --- |
| task, written follow_up | Bring back an action or check | Verify rollout before cleanup |
| inbox | Preserve a loose remark | Someone mentioned a migration risk |
| reference | Keep an issue or document findable | Link to another team's issue |
| decision | Preserve a choice and rationale | Keep blue for rollback |
| idea | Keep something nobody has decided to do | Maybe add dark mode |

Status is open or done. Default open. Completed items stay in place. A missing kind defaults to inbox on capture. Files say follow_up for a task, because versions before 0.11 know no other word. Everything Ravel prints says task. Accept both words in a file and in every input. Reject duplicate YAML keys, invalid dates, mismatched IDs, unsupported versions and empty titles. Never silently normalize broken input.

Every .md file under items must be a regular file named by its ID. Report any other .md file as malformed, except the extra versions described under Several versions of one item. Ignore dotfiles and other extensions. Reject symlinks at or below the projects directory. Create files and directories readable only by the user.

One malformed record must not hide a reminder or block unrelated work. Context, and capture with a key, fail and name every malformed file. Capture without a key still succeeds. Show, edit, done and reopen read only the requested item.

## Capture input

Read one JSON object of at most 1 MiB. Accept kind, title, body, next, waiting_on, review_on, key and source_url. Only title is required. Treat null as absent. Reject unknown or repeated fields, a title, next or waiting_on that is empty or spans lines, NUL characters, blank keys and URLs that are not http or https. Reject review_on and waiting_on on any kind except task, because only tasks are selected by them.

Normalize before writing or comparing. Trim the title, next and waiting_on. Convert CRLF to LF in the body and drop blank lines around it. An absent body equals an empty one. Compare a retry with the saved file as it is now, including hand edits.

## Commands by milestone

| Stage | Command | Behavior |
| --- | --- | --- |
| 1 | init SLUG | Create project if absent and bind current directory. Repeat safely |
| 1 | capture --json | Read one object on stdin and return id, ref, project, created_new, status, waiting_on, review_on and session |
| 1 | due [--json] | Show what is due in the project. As JSON, the bounded briefing below |
| 1 | show REF [--json] | Return id, ref, project, kind, title, status, created, completed, outcome, next, waiting_on, review_on, key, source_url, session and body, scoped to project. Without --json, print the same as text |
| 1 | done REF [--outcome TEXT] [--json] | Close a task idempotently and return id, ref, status, completed and outcome |
| 2 | hook session-start | Read a SessionStart event and report how many items are due |
| 2 | setup [--yes] | Install the skill and the hook for the agents on this machine |
| 2 | setup --remove [--yes] | Take out everything that setup added |
| 2 | setup --refresh | Update the skill if it is installed, and nothing else |
| 3 | search WORDS [--json] | Find the items in the project that hold every word, including done items |
| 3 | search WORDS --all [--json] | The same in every project |
| 3 | task TEXT [--review-on DATE] [--json] | Save a task with this title and return what capture returns |
| 3 | tasks [--json] | List every open item in the project, due or not, except ideas |
| 3 | tasks --done [--json] | List every closed item in the project except ideas, newest first |
| 3 | idea TEXT [--json] | Save an idea with this title and return what capture returns |
| 3 | ideas [--json] | List the open ideas in the project, newest first |
| 3 | ideas --dropped [--json] | List the ideas that were decided against, newest first |
| 3 | drop REF [--reason TEXT] [--json] | Close an idea idempotently and return what done returns |
| 3 | edit REF --json | Read the fields to change on stdin and return id, ref, status, waiting_on, review_on and changed |
| 3 | share REF [--to NAME] [--review-on DATE] | Print the item as a message for someone else, and with a name let it wait for them |
| 3 | resume REF | Reopen the conversation the item was saved from, or show the item |
| 3 | reopen REF [--json] | Open a closed item again and return id, ref, status, review_on and cleared |
| 3 | projects [--json] | List every project with its due count, open count without ideas, and folders on this machine |
| 3 | due --all [--json] | Explicit global review, including unassigned inbox once unbound capture exists |
| 3 | project bind SLUG PATH | Add another checkout to an existing project |
| 4 | store | Print the folder that holds the items |
| 4 | store FOLDER | Copy the items to another folder and use it from now on |
| 4 | resolve REF [--json] | Show every version of an item that two machines changed |
| 4 | resolve REF --keep N [--json] | Keep one version, remove the others and return their text |

### Names

A command that saves is singular and one that lists is plural. A command that takes a ref works on every kind and has no kind in its name, except done and drop, which record how an item ended. Done refuses an idea and drop refuses anything else, and both name the right command. A ref never shows the kind and never changes with it.

Task and idea without words list, because leaving them out has no other meaning. Both refuse the single word list. Versions before 0.11 had list for tasks, context for due and review --all for due --all. Keep these names working and leave them out of the help.

### Scope and output

Item commands allow -p SLUG to select a project explicitly. A write accepts a short reference only when it matches exactly one item. The optional key deduplicates retries within one project, including completed items. Compare normalized capture fields excluding generated fields and status. An identical retry returns the original ID with created_new false. The receipt includes status, so a retry of completed work is not mistaken for a pending reminder. Changed content under the same key is an error that names the existing ID. Without a key every capture is distinct. To postpone an item, edit its review_on.

JSON mode emits one object on stdout on success. Errors use stderr with no partial JSON. Optional values are null when absent. Exit 0 for success, 2 for invalid input or scope, 1 for storage failure. Malformed files on disk are storage failures. With no project, due returns an empty result with project null, and says how to link one without --json. Other operations fail closed until milestone 3 permits unbound capture to the global inbox. Never fall back to a different project's data. A directory bound to a project that is missing from the store is a storage failure, never an empty briefing.

Init prints a short confirmation that says whether it created the project or joined an existing one. It refuses a directory already bound to another project. It also refuses the home directory and its parents, and any directory that contains or sits inside the data store.

## Changing a saved item

Edit reads one JSON object of at most 1 MiB holding only the fields to change: title, kind, body, append, next, waiting_on, review_on, source_url, session and outcome. Null clears a field, except title and kind. Append adds a paragraph to the body and does nothing if the body already ends with it, so a retry is safe. Body replaces the whole text. Reject unknown fields, an object with nothing to change, and body together with append. The capture rules apply to every value. A new date or waiting_on needs an open item, and an outcome needs a closed one. The id, ref, key and created time never change. Changed names the fields that differ. An edit keeps no copy of the old value.

### Handing an item to someone

Share prints the title in bold, the body and the source_url as Markdown, for pasting into a chat. Leave out everything else, such as next, waiting_on, dates, the ref and the session, because it is for whoever keeps the item. Print the whole text, and say on stderr when it is longer than the 2,000 characters that Discord takes in one message. Ravel never sends anything, and sharing without a name changes nothing in the item.

With --to, also set waiting_on to the name and add the paragraph “Shared with NAME on DATE.” to the body, plus what the item waited for before, if anything. Do not add it twice on one day. Set review_on only when --review-on is given and never drop an existing date. Only a task can wait. The rules of edit apply, and nothing is printed or changed if they fail. Say on stderr whom the item waits for and when it comes back, or that nothing will bring it back. Leave these paragraphs out of later messages. There is no list of names.

### The conversation behind an item

Session names the agent and the conversation an item was saved from, as in `claude 3f2b8c1d-6a4e-4d7f-9b05-1c8e7a92d460`. The agent is claude or codex and the ID is a UUID. Capture takes it from the environment, CLAUDE_CODE_SESSION_ID or CODEX_THREAD_ID, and not from its input. An empty variable is not set. Leave the session out when neither or both are set, because an agent started by another one inherits its variable. It is not part of the request, so a retry from another conversation is still a retry and keeps the first session. Only edit changes it later. It holds no folder, because folders differ between machines.

Resume looks for the conversation in the agent's own files on this machine, reads the folder it started in from there, and replaces itself with `claude --resume ID` or `codex resume ID` in that folder. The command comes from a table in the binary and the checked ID. Never run or build a command from other text in an item. Without a terminal, print the command instead. If the item has no session, or the conversation or its folder is not on this machine, say which and show the item, with exit status 0.

Done records the current time as completed, and the outcome when one is given. Outcome - reads the text from stdin. Repeating done keeps the first time and outcome, and may add an outcome that is missing. A different outcome is an error, because edit is the way to correct one. Items closed before completed existed stay without it. Never invent a time.

Reopen sets the status to open and removes completed and outcome. Cleared returns the removed values, or null when the item was already open.

Each command holds the write lock and changes only the lines it is about. Comments, unknown fields, quoting and line endings stay as they are. When a field is written in a way that cannot be changed safely, such as a value spanning lines, fail, name the field and save nothing.

## Waiting for something

Next is one line with the very next step, for when the title does not already say it. Waiting_on is one line that says what has to happen first: a deploy, a person or another item. Both are optional.

A task that waits is due when its review_on arrives, which then means the day to check again, or when its wait is over. Without a date nothing brings it up in the meantime, so due returns how many there are as waiting, and tasks shows them in their own group.

Ravel knows that a wait is over only when waiting_on names another item and that item is done. All of the text must be a ref with its project, such as ATLAS-K7Q2. The item may be in another project, which is asked only whether that item is done. This is worked out on every read and never stored, so reopening the item starts the wait again. For anything else, someone has to clear waiting_on.

Capture and edit write such a ref in capitals. They refuse one that matches no item or several, and an item that waits for itself, because a typo would wait forever. A ref whose project is not in the store is plain text, because other trackers use names of the same shape. If the item cannot be read later, warn on stderr and keep waiting.

## Ideas

An idea is an item that nobody has decided to do. Nothing brings it up, however old it is. Due, tasks, the open count of projects and the session-start hook leave open ideas out and do not say that there are any. Only ideas, search, and commands that name the item show them.

Idea, like task, takes one or more words and joins them with spaces. It refuses text that is the ref of an item in the store, because someone who types one wants that item. Ideas returns project, as_of and items, each with the fields of a briefing record and created_on, the local day.

Edit turns an idea into a task and back, keeping the ref and the text. An idea has no review_on or waiting_on, so clear them in the same edit. Edit refuses otherwise and never drops them by itself. A closed idea keeps the status done in the file and in JSON. Text says dropped, because nobody did it. Search adds “(idea)” to the title in its text.

Versions before this kind existed report an item of kind idea as malformed, which stops every view of that project until they are updated.

## Search

Split the arguments at spaces. An item matches when every word appears somewhere in its title, body, next, waiting_on, source_url or outcome, in any order. Ignore case. A word is plain text, never a pattern, and may be part of a longer one, so worker.rs finds src/queue/worker.rs:42. A whole ref also matches its own item.

Return project, items and unreadable. Each item has id, ref, kind, status, title, next, source_url and excerpt. Excerpt is the first line that explains the match, shortened like a title, or null when the title does. Open items come first, then closed ones, each from new to old. There is no limit.

Without --all, project is the slug. Like tasks, search fails and names malformed files, because a hidden item is not the same as no result. With --all, project is null and a project that cannot be read is named in unreadable.

## Choosing the folder

Store FOLDER holds the write lock, copies every project and saves the setting only after reading the copies back. It accepts a path relative to the current directory and creates only the last part of it. Files already there with the same content are left alone, so repeating the command is safe. Dotfiles are not copied. Any other file is, readable or not. The old folder never changes.

Exit 2 for a folder that is not a directory, has a missing parent, holds other files, or overlaps the current store or a bound checkout. Exit 1, naming the items, when both folders have a file with different content, and when a project there is incomplete. Change nothing in either case.

On macOS, before reading a project with items that the sync service has not downloaded yet, say so on stderr with their number. Checking this must not start a download.

When the chosen folder is missing, every command that needs items fails with exit 1 and creates nothing. Store FOLDER then works only if the new folder already has projects.

## Several versions of one item

A sync service can add a second file for an item that two machines changed. Its name is the item ID, then a character that is not a letter or digit, then anything, ending in .md. If the item's own file exists, the project stays readable and every command uses that file. Context, list, projects, review, show, edit, done and reopen warn on stderr with the ref. Without the item's own file, the extra one is malformed.

Resolve numbers the versions from 1, which is the one in use. JSON returns id, ref, project, differs and versions. Differs names the fields that are not the same. Each version has the show fields plus version, file and problem. A version that cannot be read has only version, file and problem. The text output prints only what differs.

With --keep, hold the write lock, replace the item's file with the chosen version byte for byte and remove the others. Return id, ref, status, review_on, kept and dropped, where each dropped entry has file and the full text. Refuse a number that does not exist, and a version that cannot be read. Never choose a version automatically.

## Listing one project

Tasks shows all open items of every kind except idea, without the five-item limit. Due items come first in briefing order, then tasks by future date, then those that wait without a date, then the rest by creation time. JSON returns project, as_of and items, where each item has the briefing fields plus due. Like context, it fails and names malformed files. Without --json it prints text for a person.

List --done shows closed items instead, the most recently closed first and those without a time last. Each item has the briefing fields plus completed_on, the local date or null, and outcome, shortened like a title.

## Views across projects

Projects and due --all read every project in the store, from any directory. They are for explicit requests only. Due without --all and the hook never include another project. Projects returns as_of, projects and unreadable. Each project has project, due, open and paths. Review returns as_of, items, omitted, waiting and unreadable.

A project that cannot be read, or that is bound here but missing from the store, does not block the others. Name it in unreadable and put the details on stderr.

Without --json both commands print text for a person. The text review lists everything due, grouped by project and without the five-item limit. Replace control characters in stored text before printing it to a terminal.

## Setup

Setup connects the agents whose settings folder exists: ~/.claude or CLAUDE_CONFIG_DIR, and ~/.codex or CODEX_HOME. Fail if there is none. It writes the skill that comes with the binary to ~/.agents/skills/ravel/SKILL.md, links ~/.claude/skills/ravel to that folder unless both agents already share one, and adds the session-start hook to settings.json and hooks.json.

Print every location, and each change as it happens. Ask before the first one. When nobody can answer and --yes is missing, print the plan, change nothing and exit 2. Repeating setup changes nothing that is already right.

Plan everything before writing. Never replace or remove a skill, folder or link that setup did not create, and never rewrite settings that are not valid JSON or have an unexpected form. In either case change nothing at all. Otherwise keep every other setting, their order, the indentation and a symlink from a dotfiles setup. Recognize a Ravel hook that is already there by its command, correct its path and add a statusMessage if it has none. Codex uses that text as the name of the hook. The hook starts the binary that ran setup.

Remove takes out the same things, and a settings file that is empty without them. Refresh is for the installer, so that the instructions match the binary after an update. It never brings back a hook that the user removed.

The uninstall script runs remove first and deletes the binary only if that worked, because the hooks start it. It never deletes items or the config, and prints where they are. It refuses a program that does not answer like Ravel.

The skill is only for requests that name Ravel or use a ref. Setup never touches CLAUDE.md or AGENTS.md.

## Session-start hook

Read one JSON event on stdin and use its absolute cwd to find the project. Count what due would select, including omitted items. Print {} when unbound or empty, otherwise fixed text with the count. If an item has several versions, add a fixed sentence about it, even when nothing is due. Never print stored text or file names on stdout, write a file or read the transcript.

When the items of a project cannot be read, print a fixed sentence asking the agent to run due, put the details on stderr and exit 0. Exit 1 for an invalid event or after two seconds. Never exit 2 for an event, because clients can read it as a request to block.

## Briefing rules

1. Select open tasks with review_on absent or on/before the local date. Leave out one that has waiting_on and no date, and include one whose wait is over whatever its date. Sort dated items earliest first, then undated by creation time. Break ties by ID.
2. Append open inbox entries at least three local calendar days old, oldest first. Exclude decisions, references, ideas and all done records. Global review applies the same rules across projects and includes every unassigned open inbox entry immediately.
3. Return at most five records with id, ref, kind, title, next, waiting_on, wait_over and review_on. Limit title, next and waiting_on to 160 Unicode characters, ending a shortened one with an ellipsis. Wait_over is true when the item that waiting_on names is done. Return project, as_of, items, omitted count and waiting count. Global review adds a project field per record. Fetch body via show only when needed.
4. Reading never marks items seen or done. A due item stays eligible on every new session until completed. Agents should mention it once per session. Due never fetches Git or contacts an external service.
