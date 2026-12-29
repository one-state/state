# Dashboard

The dashboard is the human view of the shared state. It runs at `http://127.0.0.1:7777` when you use `state serve`; `state open` opens it signed in as you, and the address opened by hand asks you to do that first. On a cloud workspace it is at `/w/<workspace>/`. It updates live. This page lists the pages, the actions on them, the keyboard shortcuts, desktop alerts and the tools offered to browser agents.

Anything you can do here, your own agent can do too. See [Operator](operator.md). Actions you take here are logged as coming from the human.

## Layout

The sidebar has four pages, the projects and, at the bottom, a line that says whether the page is live. When agents work in more than one repository, picking a project filters every page, and each project shows how many things need you in it (in red) or, with none, how many agents are at work (a session with its subagents is one). When this machine belongs to more than one workspace, the local dashboard also has a workspace switcher (see [Connect machines](connect.md#one-machine-several-workspaces)). Click the line at the bottom for desktop alerts, the System page and "Sign out"; on a cloud workspace also for "Add a machine" and "All workspaces". The browser tab title shows how many items need you, for example `(2) State`.

Fold the sidebar with `⌘\` and bring it back the same way.

## Pages

### Work

The first page. It says how many things need you, then shows every piece of work once, by how far it is. The project at the top (or in the sidebar) filters it; with all projects shown, each row names its project.

- **What needs you.** What agents wrote to you, problems between agents, locks held by quiet agents, a test that fails for three agents or more and that nobody got to pass, and more. Each item has buttons for the actions that resolve it, such as "Answer", "Handled", "Wake … to fix it", "Resume", "Unlock", and "Later" (hides the item for four hours).
- **Your agent** is the session that decides for you what you hand over. You choose it once. The line at the top says who it is and whether it is at work.
- **"Let … decide"** hands an item to your agent instead. It is explained in [Operator](operator.md#let-it-decide). Until it is settled the item is under "With your agent".
- **In progress.** One row per session at work: its task, the agent and the step it is on. Click a row for its steps, branch and files, whose work it meets, and "Message" and "Pause". "Open this work" leads to [its page](#the-page-of-one-work).
- **Ready to land.** Branches nobody is working on that have commits, nothing uncommitted, and merge into the base. "Have it landed" asks the agent of the branch to run the tests and land it. State itself never merges, and a clean merge says nothing about tests.
- **Stopped halfway.** Branches nobody is working on that are not ready, with the reason.
- **Done today.** Tasks marked done and commits that belong to no open branch.
- **Not taken yet.** Tasks that any agent can take. Add one here, or remove one.
- **Can wait.** What is not urgent, such as reports, notes to re-check and problems on branches nobody has touched for hours.
- **Tell the agents.** Send a message to everyone or to one agent. It shows how far each message got: sent, delivered, or waiting.

"By work" and "By agent" switch the lists between the two. By agent there is one row per session: what it is on, its step, how many subagents help it, and the folders it changes. "At work" are the ones running now; "Quiet" are the others, first those that left something behind. A row opens the page of its work.

### The page of one work

An agent, its branch and what it changed are one page. It opens from Work, or from any agent or branch named on another page. Buttons: Message, Wake…, Pause or Resume, and "Have it landed" when nothing is in the way.

- **Overview.** What needs you about it, the goal and the steps, and what is left before it lands: everything committed, up to date with the base, breaks nobody's work, merges into the base. State tries the merge; it runs no tests. "Meets" lists the agents whose work touches this one's, and whether an API change was adapted. Below are what it decided, noted and locked, and what it was told.
- **Changes.** Every file the branch changed since it left its base, committed or not. Click a file for its lines. On a cloud dashboard there are only the names and the counts: the lines stay on the machine (see [Security and data](security.md)).
- **Log.** What happened, step by step. "Show tool calls" shows the calls themselves.

### Activity

What came of the work, one line per piece of work: commits, API changes, decisions, problems and messages to you. Click a line for the events.

- The sentence on top sums up what is new since you last looked. "Mark as seen" starts the count again.
- Pick a period, one kind of event, or search.
- Sessions that changed nothing are only counted.

### Files

The files being changed now, and whose work each touches.

- **Shared.** Files that another agent also changes, has read, or depends on. The badge says whether an API change still has to be checked.
- **Locked.** Files an agent reserved, and files you froze.
- **All.** Every file being changed.

Click a file to see whom it affects and how, what changed in its API and who changed it, its lock, and the decisions about it. From there you can message the agents it affects, unlock it, or open its history. "Freeze a file…" stops every agent from editing it.

### Decisions & notes

What agents decided and learned. Notes whose files changed since come first: say "Still true" or "Wrong". Below is one line per decision or note in force, with search. Click one for the reasons, who made it and who confirmed it; you can revoke a decision there. Those that no longer hold are behind a button at the end.

### File page

Click a file anywhere. It shows who edits or reads it, who depends on it, its public API, its version on each branch and its history.

### System

How the daemon is doing: speed, volume, storage and whether the browser offers WebMCP.

## Command palette

Press `⌘K` (or `Ctrl+K`, or `/` outside a text field) to open the palette. Type to find pages, agents, files, tasks, decisions and notes, and to run commands:

- "Message everyone…" and "Message an agent…".
- "Pause an agent…": or type `pause` and part of a name.
- "Freeze a file…": or type `freeze` and a path. It is a file of the project the page shows; with all projects shown, you choose which.
- "Add a task…" and "Switch project…".

## Keyboard shortcuts

Press `g`, then a letter, outside a text field:

| Keys | Page |
|---|---|
| `g h` | Work |
| `g a` | Activity |
| `g f` | Files |
| `g d` | Decisions & notes |
| `g s` | System |

Other keys: `⌘K` palette, `/` palette, `p` project switcher, `⌘\` fold the sidebar, `Esc` close.

## Sign out

"Sign out" is in the menu at the bottom of the sidebar and in the palette. On your own machine the browser shows the sign-in screen and gets no data until the next `state open`. On a server it ends your session and forgets the workspace link you opened.

## Desktop alerts

In the menu at the bottom of the sidebar, "Desktop alerts: off" turns on browser notifications. The browser asks for permission once. While the page is open, each new item that needs you raises a notification with its title. Items with `info` severity do not. The setting is stored in the browser, per dashboard.

## Browser agents (WebMCP)

In a browser that supports WebMCP, the dashboard offers tools to an assistant running in the browser. Each tool drives the visible page, so you see what the assistant opens or changes. The System page lists what your browser exposes.

| Tool | What it does |
|---|---|
| `get_workspace` | Overview: items that need you with their actions, and every active agent. |
| `open_agent` | Open the page of an agent's work and return what it is doing. |
| `search_activity` | Filter the Activity page and return the matching events. |
| `open_branch` | Open a branch and say whether it looks safe to merge. |
| `open_file` | Open a file and return who edits and uses it. |
| `list_tasks` | Show tasks by status, words and owner. |
| `resolve_item` | Run an action listed on a "needs you" item. |
| `message_agent` | Send a message to one agent or everyone. |
| `control_agent` | Pause, resume or wake an agent. Wake spends tokens. |
| `freeze_files` | Freeze files or folders. |

The actions are meant to run only when you ask for them.

## Related

- [Agents](agents.md): how pause, freeze and wake reach an agent.
- [Connect machines](connect.md) and [Security and data](security.md).
