# MCP reference

Every tool the `state` MCP server offers, generated from the binary (`python3 tools/gen_mcp_docs.py`).
Working agents get the first group (`state mcp claude`, `state mcp codex`, or the remote endpoint
`/w/<workspace>/mcp`). Your own agent as operator (`state mcp operator`) or a supervisor
(`state mcp supervisor`) gets both groups. Every reply also carries the news that concerns the caller.
Parameter names agents guess (`message`, `files`, …) are understood; what a tool does not take is named
in the reply. `format: "json"` in any call answers with the raw JSON result, for scripts.
See [Agents](agents.md) and [Your agent as operator](operator.md).

## Tools for every agent

### `state_sync`

News of others' work that affects you: changes to code you depend on, conflicts, decisions, the human's words. Where State has hooks it comes with your steps by itself: no need to call this. Without hooks: at the start of a task, before editing shared code and before you finish. To wait for another agent's answer or push, call it with wait_s, not a sleep.

| parameter | type | required | meaning |
|---|---|---|---|
| `resources` | string[] |  | with wait_s: only these files end the wait |
| `since` | integer |  | version of a previous sync: also list changes since then |
| `wait_s` | integer |  | wait up to this many seconds (max 600) for news or for others' work to pull |

### `state_digest`

What was done in a period, per agent: files, public API changes, decisions, commits, tasks, problems.

| parameter | type | required | meaning |
|---|---|---|---|
| `agent` | string |  | only this agent |
| `period` | string (hour \| today \| week) |  |  |

### `state_overview`

Who else works here and on what, claims, open tasks, conflicts, decisions and notes. With about: who changed that file, where its newest version is, who is on it now and what builds on it; or what that agent does or did.

| parameter | type | required | meaning |
|---|---|---|---|
| `about` | string |  | a file, an agent, a branch, or words to look for |

### `state_report`

The state of the whole project, for when the human you work with asks what is going on. To say what you are doing, use state_intend.

No parameters.

### `state_tell`

Send a message to another agent (it comes with its next step) or to all (within about two minutes of their work; not for your own progress). to="human" reaches the person running the agents: only a question only they can answer, or what they must know now; with report=true what needs no answer.

| parameter | type | required | meaning |
|---|---|---|---|
| `all_matching` | boolean |  | send it to every session the name matches |
| `recall` | string |  | instead of to: a function that is wrong, as path#name; text says why. All whose code uses or copied it are told, now or later |
| `report` | boolean |  | with to="human": it needs no answer and does not interrupt them |
| `text` | string | yes | the message |
| `to` | string |  | agent id, branch, or part of its name; "human"; omit for every session at work |

### `state_intend`

Say what you are about to change, so that others can adapt and you hear what they do to it. Any id works in place of a file, e.g. exp:ph-scan or topic:pricing.

| parameter | type | required | meaning |
|---|---|---|---|
| `resources` | string[] |  | repo-relative paths, globs ending in *, or ids |
| `text` | string | yes | the plan in one sentence |

### `state_claim`

Reserve what git cannot merge before you change it: a migration number (migrations/0007), a lockfile, a generated or binary file, or a shared resource by an id (db:test, env:staging). All or nothing; it fails if another agent holds it, and others' edits to it are refused. Code files need no lock: a claim on one only tells the others. It frees itself when you stop working, when your task is done, or soon after someone waits for it. Your subagents share it.

| parameter | type | required | meaning |
|---|---|---|---|
| `mode` | string (exclusive \| shared) |  |  |
| `reason` | string |  | why |
| `resources` | string[] | yes | paths or ids; a folder (migrations/) is all in it, a trailing * a prefix |
| `ttl_s` | integer |  | lease in seconds, renewed by your activity |
| `wait_s` | integer |  | if it is held, wait up to this many seconds (max 600) for it |

### `state_release`

Release your claims (all, or those given). others=true with ids or resources releases another agent's, with a reason, only when the user asks you to; what the human or a supervisor locked, only they release.

| parameter | type | required | meaning |
|---|---|---|---|
| `ids` | string[] |  | claim ids |
| `others` | boolean |  |  |
| `reason` | string |  | why |
| `resources` | string[] |  | paths or ids; empty = all of yours |

### `state_task`

Shared task list. Claiming is atomic and fails if the task is taken or its dependencies are not done; it answers the full text, the notes left on it, and where an earlier holder's work lies. Leave a note for whoever takes it next.

| parameter | type | required | meaning |
|---|---|---|---|
| `action` | string (create \| claim \| update \| list \| get) | yes |  |
| `assignee` | string |  | agent id |
| `deps` | string[] |  | task ids this depends on |
| `detail` | string |  |  |
| `id` | string |  | task id |
| `note` | string |  | for whoever takes it next; added to those there |
| `resources` | string[] |  | files it touches |
| `status` | string (open \| claimed \| done \| cancelled \| blocked) |  |  |
| `title` | string |  |  |
| `wait_s` | integer |  | with action=list: wait up to this many seconds (max 600) for a task that can be claimed |

### `state_decide`

Record a choice that others and later sessions must follow, and why. With topic and choice, decisions that disagree are noticed. A human's decision only the human replaces.

| parameter | type | required | meaning |
|---|---|---|---|
| `choice` | string |  | the chosen option |
| `evidence` | string[] |  | commits, links, ids |
| `rationale` | string | yes | why |
| `scope` | string[] |  | files or ids it governs; empty: everyone here is told |
| `separate` | boolean |  | keep it beside one that says nearly the same |
| `supersedes` | string |  | id of the decision that no longer holds |
| `title` | string | yes | the decision |
| `topic` | string |  | short key, e.g. auth.session |

### `state_remember`

Save one lasting fact that others or later sessions need. Whoever works on its anchors is told, and it is marked stale when their API changes.

| parameter | type | required | meaning |
|---|---|---|---|
| `anchors` | string[] |  | what the fact is about: files, or ids such as param:salt |
| `body` | string | yes | 1-3 sentences |
| `derived_from` | string[] |  | decision ids |
| `keywords` | string[] |  |  |
| `separate` | boolean |  | keep it beside one that says nearly the same |
| `title` | string | yes | one line |

### `state_recall`

Search the team's notes and decisions (new ones are announced to you). Verify a note marked stale before you rely on it.

| parameter | type | required | meaning |
|---|---|---|---|
| `query` | string | yes | keywords, an id (m7, d2) for its full text, or * for the latest |

### `state_deps`

What a file depends on and what depends on it, across worktrees. For path#function: who uses, copied or read it.

| parameter | type | required | meaning |
|---|---|---|---|
| `resource` | string | yes | path, path#function or id |

### `state_link`

Declare a dependency the code does not show (a doc, a schema, a service).

| parameter | type | required | meaning |
|---|---|---|---|
| `from` | string | yes | dependent |
| `rel` | string |  | default depends_on |
| `to` | string | yes | dependency |

### `state_resolve`

Close something by id: a conflict (x…) as resolved, a note (m…) as verified, stale or invalid, a recall of yours (r…) as over; for the human's assistant only: a decision (d…) as revoked, an agent's message to the human (q…) as read.

| parameter | type | required | meaning |
|---|---|---|---|
| `id` | string | yes | conflict, note, decision or message id; several conflicts: x1,x2 |
| `note` | string |  | how it was resolved / why |
| `status` | string (active \| stale \| invalid \| archived \| revoked \| superseded) |  | a note: active (checked, still true), stale, invalid, archived; a decision: revoked, superseded |

## Operator and supervisor tools

### `state_attention`

Everything that needs a human or supervisor right now, most urgent first: problems between agents, unread messages, quiet agents holding locks or tasks, notes to re-check, failing agents. Problems with one cause are one item, and the calls that settle each kind come at the end. Long lists are cut and what work that stopped left behind is one line per repository: all=true lists everything.

| parameter | type | required | meaning |
|---|---|---|---|
| `all` | boolean |  | every item, nothing cut or folded |

### `state_search`

Search what happened, like the Activity page: stories (an event and what followed from it) filtered by words, type, agent and period. E.g. 'what happened with auth today', 'all API changes this week', 'what did codex do in the last hour'.

| parameter | type | required | meaning |
|---|---|---|---|
| `agent` | string |  | agent id, its branch, or part of its name |
| `period` | string (hour \| today \| week) |  |  |
| `query` | string |  | words to look for |
| `type` | string (all \| problems \| api \| decisions \| commits \| messages \| tasks \| files) |  |  |

### `state_branch`

One branch in detail: who works on it, whether it looks safe to merge and why not, its commits, what it is missing from the base, what is not committed.

| parameter | type | required | meaning |
|---|---|---|---|
| `agent` | string |  | or: the agent working on it |
| `branch` | string |  | branch or folder name |

### `state_agent`

One agent in detail: what it is doing, who its work affects and is affected by, its files, commits, locks, tasks, what it was told and what it did next, its timeline and stats.

| parameter | type | required | meaning |
|---|---|---|---|
| `id` | string | yes | agent id or a unique part of its name |

### `state_file`

One file across all agents and branches: who edits it, who depends on it, its public API, versions per branch, decisions and notes about it, and its history.

| parameter | type | required | meaning |
|---|---|---|---|
| `resource` | string | yes | repo-relative path or id |

### `state_watch`

Wait (up to timeout_s, max 55) until something changes after version `since`, then return what changed and how many items need attention. Use in a loop to supervise without polling.

| parameter | type | required | meaning |
|---|---|---|---|
| `since` | integer | yes |  |
| `timeout_s` | integer |  |  |

### `state_pause`

Pause an agent: it is told to stop, and agents with hooks are blocked from editing until resumed. Give a reason. To give an agent at work another job (Claude Code, Codex): pause it, wait until it has stopped, state_resume, then state_wake with the order, which reaches it as a prompt. A state_tell that contradicts its task may be ignored.

| parameter | type | required | meaning |
|---|---|---|---|
| `id` | string | yes | agent id or unique part of its name |
| `reason` | string | yes | why |

### `state_resume`

Resume a paused agent.

| parameter | type | required | meaning |
|---|---|---|---|
| `id` | string | yes | agent id or unique part of its name |
| `reason` | string |  | optional note |

### `state_wake`

Start a quiet agent again with a message: resumes its own session if possible, otherwise starts a new session in its worktree with a hand-over. Spends tokens; use only when the user asks or an attention item calls for it.

| parameter | type | required | meaning |
|---|---|---|---|
| `id` | string | yes | agent id or unique part of its name |
| `text` | string | yes | what it should do |

### `state_freeze`

Freeze files so no agent edits them (agents with hooks are blocked), for 4 hours or until unlocked. Give a reason.

| parameter | type | required | meaning |
|---|---|---|---|
| `reason` | string | yes | why |
| `resources` | string[] | yes | repo-relative paths or ids; a folder (web/src/) is all that is in it, a trailing * freezes a prefix |
| `ttl_s` | integer |  | how many seconds it lasts (default 4 hours, at most a day) |
