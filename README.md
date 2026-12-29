# Ravel

Keep the good suggestions your coding agent makes, and decide later what to do with them. [See how it works](https://khangal.github.io/ravel/).

Agents often end their work with a list: fix this next, clean that up, maybe replace this library. Many of these are worth keeping, few have to happen now, and all of them get lost in an old conversation. Tell the agent which ones to save:

> Save 1 and 3 in ravel as tasks and the rest as ideas.

- **A task** is something you will do. It comes up in a later session, on the day you choose or once something else has happened. Without either, it comes up in every new session until it is done.
- **An idea** is something you have not decided on. It stays out of the way until you ask for it. You can make it a task later, or drop it with a reason.

Each one keeps its reason and gets a short ref, and nothing is started until you say so. The same works for anything you put off yourself, such as a check two days after a deploy. Your items are there when you return to the project, even if you switch agents or machines.

**Milestone 1 works** · saving tasks and ideas, bringing them back and closing them is built and tested. `ravel setup` connects it to [Claude Code and Codex](integrations/README.md). Views across projects are built. So are search and sharing items between machines through a folder such as Dropbox. The unassigned inbox is not.

## The first workflow

| When | What happens |
| --- | --- |
| Monday, after a deploy | You tell Claude Code, “Save in ravel: keep blue for rollback, and in two days check the error rate before removing it.” |
| Same turn | Claude saves one follow-up, including the rollback reason and verification step, and confirms the date. You can close the session immediately. |
| Tuesday | The follow-up stays out of the briefing. It remains searchable. |
| Wednesday or your next visit | Codex opens the same project and says, “Blue is still the rollback target. Check the error rate before deciding whether to remove it.” |
| After verification | You decide what to do. The agent marks the follow-up done and the reminder stops appearing. It records when and how the work ended. |

If you never open a session, there is no notification. Run `ravel due --all` to see work from projects you haven't visited.

## Install

On an Apple Silicon Mac, without Rust:

```sh
curl -fsSL https://raw.githubusercontent.com/khangal/ravel/main/install.sh | sh
```

This puts the latest release in ~/.local/bin. Run it again to update. Set RAVEL_INSTALL_DIR to choose another directory. On an Intel Mac or Linux, install with Rust: `cargo install --locked --git https://github.com/khangal/ravel`.

## Connect your agent

```sh
ravel setup
```

This shows what it will change and asks first. It installs a skill, which tells Claude Code and Codex how to use Ravel, and a hook, which reminds a new session of due items:

| Location | What it is |
| --- | --- |
| ~/.agents/skills/ravel/SKILL.md | The skill, read by Codex |
| ~/.claude/skills/ravel | A link to it for Claude Code |
| ~/.claude/settings.json, ~/.codex/hooks.json | The reminder, added to your own settings |

Agents use Ravel only when you name it: “remember this in ravel”, “what is due in ravel”, or a ref like ATLAS-K7Q2. A plain “remember this” has nothing to do with Ravel. Your CLAUDE.md and AGENTS.md are never touched.

In Codex, run `/hooks` once and trust the new hook. `ravel setup --remove` undoes everything.

## Try it

```sh
cd ~/dev/atlas
ravel init atlas
ravel task "Check the error rate" --review-on 2027-01-04
ravel tasks
ravel done ATLAS-K7Q2 --outcome "Rate is back to normal"
```

Every task and idea has a short ref like ATLAS-K7Q2, shown when you save or list it. It never changes, also when an idea becomes a task. Say “look at ATLAS-K7Q2” to your agent instead of describing the task. It works from any folder.

To change an item, tell your agent “move ATLAS-K7Q2 to Monday”. The ref stays the same. By hand:

```sh
echo '{"review_on": "2027-01-04"}' | ravel edit ATLAS-K7Q2 --json
ravel reopen ATLAS-K7Q2           # closed by mistake
```

To look around yourself:

```sh
ravel tasks           # every open task in this project, due or not
ravel tasks --done    # what was finished, when and how it ended
ravel ideas           # ideas you have not decided on
ravel due             # what is due in this project
ravel due --all       # what is due in every project
ravel show ATLAS-K7Q2 # one task or idea in full
ravel search queue    # both kinds with this word, closed ones included
ravel projects        # every project with its due and open tasks
```

### Work that waits

Often you don't know the day, only what has to happen first. Say “save in ravel: after the 2.4 deploy, check the retries” and the agent saves that condition instead of guessing a date. The item stays out of your way under Waiting in `ravel tasks`.

- If it waits for another item, such as ATLAS-K7Q2, it comes back by itself when that one is done.
- For a deploy or a person, say when it has happened, as in “2.4 is out, update ravel”. You can also give a day to check again.

### Ideas you have not decided on

```sh
ravel idea "Add dark mode"    # save one
ravel ideas                   # list them
```

Or tell your agent “save this as an idea in ravel”, which can add notes. Ideas stay out of `ravel tasks`, the open count and every reminder. Only `ravel ideas` and `ravel search` show them.

- To do one, say “we're doing ATLAS-K7Q2”. It becomes a normal item with the same ref and notes.
- To decide against one, run `ravel drop ATLAS-K7Q2 --reason "Nobody asked for it"`. `ravel ideas --dropped` lists those.
- To move an item there, say “make ATLAS-K7Q2 an idea”. Its date is cleared.

Ravel 0.9 and older cannot read a project that holds an idea. Update every machine before you save the first one.

### Ask someone else

```sh
ravel share ATLAS-K7Q2 | pbcopy    # then paste it into Discord or another chat
```

This copies the title, the notes and the link, without your next step, dates or session. Read it before you paste it, because notes can name servers or files. Ravel sends nothing itself.

Add a name to let the item wait for that person, and a day to bring it up again if you hear nothing:

```sh
ravel share ATLAS-K7Q2 --to Bob --review-on 2027-01-04 | pbcopy
ravel search Bob                   # what you gave to Bob
```

### Back to the conversation

An item saved by Claude Code or Codex remembers the conversation it came from. To continue there, with everything that was said:

```sh
ravel resume ATLAS-K7Q2
```

This opens the agent in the folder where the conversation took place. Conversations stay on the machine where they happened, so on another one Ravel says so and shows the item instead.

## Use it on two machines

Keep the items in a folder that Dropbox or a similar service syncs. On the machine that has your items:

```sh
ravel store ~/Dropbox/ravel
```

It copies everything, checks the copy and uses that folder from then on. The old folder stays as it was. When the folder has synced, run the same command on the other machine. It adds the items that exist only there. Then link each project:

```sh
cd ~/dev/atlas
ravel init atlas
```

- In Finder, choose “Make Available Offline” for the folder on each machine. Otherwise Ravel has to download items before it can read them, and says so while you wait.
- If the folder goes missing, for example because Dropbox is signed out, Ravel stops with an error. It never starts an empty list.
- If you change the same item on both machines before they sync, Dropbox keeps two files. Ravel uses the first, warns you, and `ravel resolve ATLAS-K7Q2` shows both so you can keep one.

The folder holds your notes as plain text, so anyone with access to it can read them.

## Uninstall

```sh
curl -fsSL https://raw.githubusercontent.com/khangal/ravel/main/uninstall.sh | sh
```

This removes the skill and the reminder from Claude Code and Codex, and then the program. Your tasks, ideas and linked projects stay, and it prints where they are. If you installed Ravel with Rust, run `ravel setup --remove && cargo uninstall ravel` instead.

## Start development

Open this folder in Codex or Claude Code. Use this prompt for the next session.

> Read AGENTS.md and implement the next unchecked milestone from ROADMAP.md. Start with a failing test. Demonstrate the result in a temporary home. Leave my real config, Git remotes and agent settings untouched.

- [SPEC.md](SPEC.md) defines commands, storage and the briefing.
- [ARCHITECTURE.md](ARCHITECTURE.md) covers local writes, project discovery and sharing between machines.
- [ROADMAP.md](ROADMAP.md) lists acceptance tests in implementation order.
- [integrations/README.md](integrations/README.md) explains the agent handoff.
- [fixtures/README.md](fixtures/README.md) gives a reproducible test scenario.
- [docs](docs) is the website: plain files that GitHub Pages serves, with nothing to build.

## Design choices

Keep one Markdown file per item, outside your source code, in a folder you can sync with a service you already use. Keep machine-specific checkout paths in local config. Give agents a narrow JSON interface. Postpone SQLite until search performance warrants a rebuildable index. No hosted service, embedded model or daemon is needed.

## Release

Releases are built on an Apple Silicon Mac, not on GitHub. Set the version in Cargo.toml, run `cargo check` to update Cargo.lock and commit. Then run:

```sh
sh release.sh
```

It tests and builds a clean copy of the commit, pushes main and the version tag, and publishes the binary. Run it again if it stops halfway.

## License

[MIT](LICENSE)
