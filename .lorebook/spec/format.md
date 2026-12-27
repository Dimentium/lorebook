```toml
key = "spec-format"
kind = "spec"
area = "format"
state = "active"
version = "v-95234d6753dbe6cf"
seq = 17
base = "v-6748474f1243fefe"
author = "agent"
human = false
adr = false
title = "format spec"
at = 2026-12-27
```

# Record format

- Agents read memory from the SQLite store through lb, never from the export: the export in git is transport. In lb each worktree's store is a cache of its checkout's export. (decisions 14, 38)
- The export lives in .lorebook/ at the repository root, for lb and for cm. (decision 21)
- One deterministic file per record, written only by lb; lb check refuses anything else; an edit on a stale base is refused. (decision 18)
- A branch carries its pending versions in its export; merged into main they are active. (decision 39)
- A decision gets its number at add; lb renumber moves the branch's new records off numbers main took, before or after the pull; main wins. (decision 39)
- Default kinds: decision, spec, logic, map, plan, doc; more in lorebook.toml. Areas have parent and code paths. (decision 26)
- Links: replaces (new decision to old; the old one gets state replaced and replaced_by), why (rule to decision), refs (record to code). No cycles.
- A memory that cm owns is read as it is: writes refused, no seal check. For cm's old export in docs/memory: lb init --cm reads it in place, lb import --cm imports it. (decisions 22, 43)
- The version is a hash of the content and seals it: check finds edits made without lb. (decision 34)
- A kind with export = false stays in the store only and survives sync. (decision 49)
- Records of a kind with skip_similar = true are not compared for similarity with any record, as those of spec are not. (decision 99)
- Lessons: the cue in cue_* head fields, body Cue/Lesson/Evidence; written active; picked by cm's rule. (decision 51)
- Conflicts: one record of the service kind conflict per pair; open while both sides are active and there is no explanation, never a stored state; not exported when a side is not. (new-conflict-link)
- One conflict written differently on two branches stays ambiguous until somebody decides; renumber keeps its id and moves its sides. (new-conflict-merge)
- Refs and area paths name files, folders and globset masks relative to the project root; :line and #anchor stay in the text and do not match. (decision "What a ref and an area path can name")
- What git and the index know about links stays outside the export; refs and paths are never rewritten for a rename. (decision "Links follow files through confirmed renames")
- A lesson in the form Cue/Lesson/Evidence can be changed by one field; a free-text lesson only as a whole. The host's description of its tasks and the warnings are never stored or exported. (decision "The host describes its tasks; a lesson no task fits is reported")
- `id` in lorebook.toml is the same in every copy of a book; `about` in an include says what belongs in that memory. (decision 100)
- Links do not cross memories; a record that moves gets its number and its version in the new memory. `name:KEY` in a text is a key of another memory and is never rewritten. (decision 101)
