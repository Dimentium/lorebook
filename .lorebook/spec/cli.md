```toml
key = "spec-cli"
kind = "spec"
area = "cli"
state = "active"
version = "v-2d423ede61c18d4a"
seq = 25
base = "v-2562381fff42345c"
author = "agent"
human = false
adr = false
title = "cli spec"
at = 2026-12-27
```

# lb command

- Every command: --json, no questions, a fixed exit code table, -C PATH. (decision 9)
- `lb check` is the check for CI: it refuses export files that lb did not write, and checks heads, links, cycles, limits, numbers and refs. (decisions 11, 18)
- `lb stale` finds records whose linked code changed, was renamed or went away after them, also through the area. (decision "lb status, history and stale read git; stale follows links")
- `lb sync` brings the store up to this checkout's export. (decision 38)
- `lb status`, `lb renumber`, `lb history`, `lb stale`, `lb pending` read git; outside git they exit 6. (decisions 39, 40) (decision "lb status, history and stale read git; stale follows links")
- Exit codes: 0 done, 1 failed, 2 bad arguments, 3 not found, 4 check found problems, 5 stale base, 6 refused by a rule, 7 owned by cm, 8 done with new warnings. (decision 33)
- `lb adopt` takes files lb did not write into the memory as they are. (decision 34)
- `lb conflict add`, `lb conflicts [--all]`, `lb conflict resolve` and `lb retire`; `lb show` gives a record's conflicts. (new-conflict-link)
- Findings of `lb check` are errors (exit 4) or warnings (exit 0 when alone); an open conflict is a warning. Similar records and cues that never come are new warnings: exit 8 when there is no error. (decision 57)
- `lb refs for PATH` and `lb refs files KEY|area:KEY` show links both ways; a direct link comes before one through the area. (decision "What a ref and an area path can name")
- `lb refs suggest` writes nothing; `lb refs apply` adds the chosen links of a saved list, all or none. (decision "Links are suggested to a list and applied from it by choice")
- `lb check` reports links that are lost, unclear or cannot be read; a rename is no finding. (decision "What lb check says about links")
- `lb context` prints its text as it is counted; a budget under the mandatory part exits 6 and names the smallest one that works (`minimum_budget` with --json). The commands it prints run in the folder where it ran, with the same -C. (decision "lb context ranks chunks inside a strict budget and keeps mandatory rules")
- `lb view` serves the memory to the browser of this computer, read only, until Ctrl+C, also when its starter ignores Ctrl+C: 127.0.0.1 alone, a key for each session, a one-time ticket for the opened browser. `--json` prints one line and opens nothing. (new-view-session)
- After `lb add` and `lb edit` code 8 means saved: never repeat the command. `--json` has `saved`, `new_warnings`, `cue_status` and `diagnostics`; every older field stays. (decision "Exit code 8: done, with new warnings")
- `lb add` and `lb edit` take the fields of a lesson: `--cue-area`, `--cue-stack`, `--cue-role`, `--cue-failure`, `--lesson`, `--evidence`; `--cues FILE` on add, edit and check is the host's description of its tasks. (decision "The host describes its tasks; a lesson no task fits is reported")
- `--extra NAME=TEXT` on add and edit sets a head field of the project's own; a name again makes a list, `NAME=` removes it on an edit. (decision 98)
- `lb agent install`, `lb agent uninstall`: `--agent`, `--dry-run`; `--json` lists `changed`, `deleted`, `conflicts` and, for install, the mode and limitations of each client. (new-agent-install)
- `lb agent hook CLIENT` reads one event from stdin and prints the answer of the client's protocol or nothing (`{}` for Cursor); always exit 0. (new-hook-clock)
- `lb mcp` speaks JSON-RPC over stdin and stdout until stdin ends; tools answer as the commands, errors carry their exit code. (new-session-mcp)
- lb reads the git dir, the branch and the branches of a plain checkout from its files and asks git in every other case; on macOS it starts the git behind /usr/bin/git directly. (new-git-files)
- `lb book` lists the included memories; `lb book new NAME --about …` makes one in books/NAME with an id, and never a second one of a name that lorebook.toml has. (decision 100)
- `lb move KEY… --to BOOK` moves records with all their links or not at all; a text that names a record in the other place is a note, not an error. (decision 101)
- `lb check --books` checks this memory and the books of its lorebook.toml: 4 for a problem or a missing book, else 8, else 0; every result names its book. (decision 103)
- `lb renumber --books` renumbers this memory and its books in the same git checkout, after all of them were read; it skips a book of another repository and a missing one. (decision 104)
- `lb merge-config` writes lorebook.toml with the includes that both sides of a merge added, from git's index; it refuses anything else with 6, also a file whose bytes are neither our version nor what the merge wrote (AUTO_MERGE), and stages nothing. (decision 105)
