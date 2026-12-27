//! State's hooks and MCP servers in the configs of the agents on this machine: Claude Code, Codex,
//! Grok Build, Antigravity, Gemini CLI, Copilot CLI, OpenCode, Pi, Hermes. The last three get a small
//! plugin instead of hooks (`plugins.rs`).
//!
//! Config files are only ever extended: other hooks and MCP servers stay untouched, and the
//! first change to a file keeps a `<file>.before-state` copy.

use crate::daemon::{exe, run};
use crate::grants::{self, Grant};
use crate::plugins::Plugin;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

fn hook_cmd(kind: &str) -> String {
    let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
    let hook = exe().with_file_name("state-hook");
    if hook.exists() {
        format!("{} {kind}", q(&hook))
    } else {
        format!("{} hook {kind}", q(&exe()))
    }
}

pub fn on_path(bin: &str) -> bool {
    std::env::var("PATH").unwrap_or_default().split(':').any(|d| Path::new(d).join(bin).is_file())
}

fn backup(path: &Path) -> std::io::Result<()> {
    let b = PathBuf::from(format!("{}.before-state", path.display()));
    if path.exists() && !b.exists() {
        // half a copy is none
        std::fs::copy(path, &b).inspect_err(|_| drop(std::fs::remove_file(&b)))?;
    }
    Ok(())
}

/// A missing or empty file reads as `{}`. A file we cannot read or parse (comments, trailing
/// commas, a half-written file) is an error: State never rewrites what it could not read.
pub fn read_json(path: &Path) -> Result<Value, String> {
    let left = |why: &str| format!("{} {why}, left it alone", path.display());
    let text = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(left(&format!("cannot be read ({e})"))),
        Ok(s) => s,
    };
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_str(&text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(left("is not a JSON object")),
        Err(_) => Err(left("is not plain JSON (a comment or a trailing comma?)")),
    }
}

/// Only what changed is written anew: the rest of the file keeps its order and formatting.
pub fn write_json(path: &Path, v: &Value, plan: &Plan) -> Result<(), String> {
    if plan.dry {
        return Ok(());
    }
    let e = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    // (what State is taken out of is no copy from before State: it made that file itself)
    if plan.add {
        backup(path).map_err(e)?;
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(e)?;
    }
    let was = std::fs::read_to_string(path).unwrap_or_default();
    std::fs::write(path, crate::keepjson::rewrite(&was, v)).map_err(|err| {
        // a full disk: back to what it was
        let _ = std::fs::write(path, was);
        e(err)
    })
}

/// Whether a hook command is State's: it runs `state-hook KIND` or `state hook KIND` (or this
/// binary's own name, if it has another).
fn is_ours(h: &Value) -> bool {
    let me = exe().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let words: Vec<&str> = h["command"].as_str().unwrap_or("").split_whitespace().map(|w| w.trim_matches(['\'', '"']).rsplit('/').next().unwrap_or("")).collect();
    words.contains(&"state-hook") || words.windows(2).any(|w| w[1] == "hook" && (w[0] == "state" || w[0] == me))
}

/// An event's hook groups without State's own hooks. A group that also holds someone else's stays.
fn without_ours(groups: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for g in groups.as_array().into_iter().flatten() {
        let Some(hs) = g["hooks"].as_array().filter(|hs| hs.iter().any(is_ours)) else {
            out.push(g.clone());
            continue;
        };
        let rest: Vec<Value> = hs.iter().filter(|h| !is_ours(h)).cloned().collect();
        if !rest.is_empty() {
            let mut g = g.clone();
            g["hooks"] = json!(rest);
            out.push(g);
        }
    }
    out
}

/// Antigravity: `~/.gemini/config/hooks.json`, or a repository's `.agents/hooks.json`, maps hook
/// names to definitions; ours is "state".
pub fn merge_antigravity_hooks(path: &Path, plan: &Plan) -> Result<bool, String> {
    let mut cfg = read_json(path)?;
    let cmd = hook_cmd("antigravity");
    let handler = json!({"type": "command", "command": cmd, "timeout": 5});
    let tools = json!([{"matcher": "*", "hooks": [handler.clone()]}]);
    let want = json!({"SessionStart": [handler.clone()], "PreInvocation": [handler.clone()], "PreToolUse": tools.clone(), "PostToolUse": tools, "Stop": [handler]});
    if plan.add && cfg["state"] == want {
        return Ok(false);
    }
    if plan.add {
        cfg["state"] = want;
    } else if cfg.as_object_mut().unwrap().remove("state").is_none() {
        return Ok(false);
    }
    write_json(path, &cfg, plan)?;
    Ok(true)
}

/// Grok Build (formerly Cursor): `~/.cursor/hooks.json`, `{"version": 1, "hooks": {event: [..]}}`.
fn merge_grok_hooks(path: &Path, plan: &Plan) -> Result<bool, String> {
    let mut cfg = read_json(path)?;
    let before = cfg.clone();
    if cfg["version"].is_null() && plan.add {
        cfg["version"] = json!(1);
    }
    if cfg["hooks"].is_null() {
        if !plan.add {
            return Ok(false);
        }
        cfg["hooks"] = json!({});
    }
    let events = ["sessionStart", "beforeSubmitPrompt", "preToolUse", "postToolUse", "afterFileEdit", "stop", "sessionEnd"];
    if !cfg["hooks"].as_object().is_some_and(|o| events.iter().all(|e| o.get(*e).is_none_or(|v| v.is_array()))) {
        return Err(format!("{} has hooks in a form State does not know, left it alone", path.display()));
    }
    for ev in events {
        let mut kept: Vec<Value> = cfg["hooks"][ev].as_array().cloned().unwrap_or_default().into_iter().filter(|h| !is_ours(h)).collect();
        if plan.add {
            kept.push(json!({"command": hook_cmd("grok"), "timeout": 5}));
        }
        if kept.is_empty() {
            cfg["hooks"].as_object_mut().unwrap().remove(ev);
        } else {
            cfg["hooks"][ev] = Value::Array(kept);
        }
    }
    if cfg == before {
        return Ok(false);
    }
    write_json(path, &cfg, plan)?;
    Ok(true)
}

/// Copilot CLI: a file of State's own among its hooks, `~/.copilot/hooks/state.json`. Configured under
/// Claude Code's names, the events come with Claude Code's payloads.
fn wire_copilot(path: &Path, plan: &Plan) -> Result<bool, String> {
    let now = read_json(path)?;
    let theirs = |h: &Value| !is_ours(h);
    if now["hooks"].as_object().is_some_and(|o| o.values().any(|v| v.as_array().is_none_or(|a| a.iter().any(theirs)))) {
        return Err(format!("{} has hooks that are not State's, left it alone", path.display()));
    }
    if !plan.add {
        if path.exists() && !plan.dry {
            std::fs::remove_file(path).map_err(|e| format!("cannot delete {}: {e}", path.display()))?;
        }
        return Ok(now != json!({}));
    }
    // (it refuses every tool call when the program of this hook is gone; `exec` keeps the hook a child
    // of Copilot itself: `process.rs`)
    let hook = hook_cmd("copilot");
    let program = hook.strip_suffix(" copilot").and_then(|h| h.strip_suffix(" hook").or(Some(h))).unwrap_or(&hook);
    let run = json!([{"type": "command", "command": format!("[ -x {program} ] || exit 0; exec {hook}"), "timeoutSec": 5}]);
    let events: serde_json::Map<String, Value> = events("copilot").iter().map(|e| (e.to_string(), run.clone())).collect();
    let want = json!({"version": 1, "hooks": events});
    if now == want {
        return Ok(false);
    }
    write_json(path, &want, &Plan { add: false, ..*plan })?;
    Ok(true)
}

/// Claude Code's, Codex's and Gemini CLI's hooks file: add (or refresh) State's group for every event, or take it
/// out, keeping everyone else's hooks. Whether the file changed.
pub fn wire_hooks(path: &Path, kind: &str, plan: &Plan) -> Result<bool, String> {
    let by_hand = |e| if plan.add { format!("{e}; no hooks, so no news: fix the file and run this again, or run `{}` on {} by hand", hook_cmd(kind), events(kind).join(", ")) } else { e };
    let mut cfg = read_json(path).map_err(by_hand)?;
    if !merge_hooks(&mut cfg, kind, plan.add).map_err(|e| by_hand(format!("{} {e}, left it alone", path.display())))? {
        return Ok(false);
    }
    write_json(path, &cfg, plan)?;
    Ok(true)
}

/// The hooks State listens to.
fn events(kind: &str) -> &'static [&'static str] {
    // Claude Code also says when a subagent starts and ends, and reports a failed step apart
    const CLAUDE: &[&str] = &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "SubagentStart", "SubagentStop", "Stop", "SessionEnd"];
    const NATIVE: &[&str] = &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "Stop", "SessionEnd"];
    const GEMINI: &[&str] = &["SessionStart", "BeforeAgent", "BeforeTool", "AfterTool", "AfterAgent", "SessionEnd"];
    const COPILOT: &[&str] = &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "SubagentStop", "Stop", "SessionEnd"];
    match kind {
        "claude" => CLAUDE,
        "gemini" => GEMINI,
        "copilot" => COPILOT,
        _ => NATIVE,
    }
}

/// Claude Code asks State before what may be refused (edits, shell) and before State's own tools:
/// that hook says which subagent makes the call.
const CLAUDE_MATCHER: &str = "^(Write|Edit|MultiEdit|NotebookEdit|apply_patch|Bash|mcp__state__.*)$";

fn merge_hooks(cfg: &mut Value, kind: &str, add: bool) -> Result<bool, String> {
    let before = cfg["hooks"].clone();
    if before.is_null() && !add {
        return Ok(false);
    }
    let mut hooks = match &before {
        Value::Null => serde_json::Map::new(),
        Value::Object(o) if events(kind).iter().all(|e| o.get(*e).is_none_or(|v| v.is_array())) => o.clone(),
        _ => return Err("has hooks in a form State does not know".into()),
    };
    for &ev in events(kind) {
        let was = hooks.get(ev).cloned().unwrap_or(json!([]));
        let mut g = json!({"hooks": [{"type": "command", "command": hook_cmd(kind), "timeout": if kind == "gemini" { 3_000 } else { 3 }}]});
        if kind == "claude" && ev == "PreToolUse" {
            g["matcher"] = json!(CLAUDE_MATCHER);
        }
        let mut kept = without_ours(&was);
        if add {
            // already there: it keeps its place among the others
            if was.as_array().is_some_and(|w| w.contains(&g) && w.len() == kept.len() + 1) {
                continue;
            }
            kept.push(g);
        }
        if kept.is_empty() {
            hooks.remove(ev);
        } else {
            hooks.insert(ev.into(), Value::Array(kept));
        }
    }
    let after = Value::Object(hooks);
    if after == before {
        return Ok(false);
    }
    if !add && after == json!({}) {
        cfg.as_object_mut().map(|o| o.remove("hooks"));
    } else {
        cfg["hooks"] = after;
    }
    Ok(true)
}

pub fn merge_mcp(path: &Path, args: &[&str], plan: &Plan) -> Result<bool, String> {
    merge_server(path, args, json!({}), plan)
}

/// `more`: what this agent wants to know of a new server beside its command.
fn merge_server(path: &Path, args: &[&str], more: Value, plan: &Plan) -> Result<bool, String> {
    let mut cfg = read_json(path).map_err(|e| format!("{e}; add the server `state` ({} {}) by hand", exe().display(), args.join(" ")))?;
    let want = json!({"command": exe().to_string_lossy(), "args": args});
    let now = &cfg["mcpServers"]["state"];
    if plan.add && now["command"] == want["command"] && now["args"] == want["args"] {
        return Ok(false);
    }
    if plan.add {
        match &cfg["mcpServers"] {
            Value::Null => cfg["mcpServers"] = json!({}),
            Value::Object(_) => {}
            _ => return Err(format!("{} has MCP servers in a form State does not know, left it alone", path.display())),
        }
        // what a person added to it (an `env`) stays
        match cfg["mcpServers"]["state"].as_object_mut() {
            Some(s) => s.extend(want.as_object().cloned().unwrap_or_default()),
            None => {
                let mut new = want;
                for (k, v) in more.as_object().into_iter().flatten() {
                    new[k] = v.clone();
                }
                cfg["mcpServers"]["state"] = new;
            }
        }
    } else if let Some(m) = cfg["mcpServers"].as_object_mut() {
        if m.remove("state").is_none() {
            return Ok(false);
        }
        if m.is_empty() {
            cfg.as_object_mut().map(|o| o.remove("mcpServers"));
        }
    } else {
        return Ok(false);
    }
    write_json(path, &cfg, plan)?;
    Ok(true)
}

/// What to do to the agents' configs.
#[derive(Clone, Copy)]
pub struct Plan {
    /// put State's hooks and servers in; false: take them out
    pub add: bool,
    /// only say what it would do
    pub dry: bool,
    /// the server of the person's own assistant too
    pub operator: bool,
}

/// One agent program on this machine, and how its wiring went.
#[derive(Default)]
pub struct Wired {
    pub name: &'static str,
    /// in place now (when unwiring: taken out)
    pub what: Vec<&'static str>,
    /// a dry run: what would be added
    pub todo: Vec<&'static str>,
    /// what did not work, or is left to the person
    pub notes: Vec<String>,
    /// where the program keeps whether its agents may call State's tools
    pub grant: Option<Grant>,
}

impl Wired {
    /// One part of the wiring: `Ok(true)` when it changed something.
    fn part(&mut self, plan: &Plan, what: &'static str, r: Result<bool, String>) -> bool {
        match r {
            Ok(true) if plan.dry => self.todo.push(what),
            Ok(changed) if plan.add || changed => self.what.push(what),
            Ok(_) => {}
            Err(e) => {
                self.notes.push(e);
                return false;
            }
        }
        true
    }

    /// May its agents call State's tools: for `state up` to ask. Taken out again with the rest.
    fn granted(&mut self, plan: &Plan, grant: Option<Grant>) {
        if !plan.add {
            if let Some(g) = &grant {
                self.part(plan, "permission", grants::take_back(&g.file, plan));
            }
        } else if self.what.contains(&"MCP") || self.todo.contains(&"MCP") {
            self.grant = grant;
        }
    }

    /// The agent gets State's news and can be held: its hooks are in place.
    pub fn hears(&self) -> bool {
        self.what.contains(&"hooks")
    }

    /// An MCP server the agent's own CLI keeps. `there`: what its config says of it now.
    fn cli_mcp(&mut self, plan: &Plan, at: &Folder, cli: &str, server: &str, mode: &str, there: Option<Server>) {
        let what = if mode == "operator" { "operator MCP" } else { "MCP" };
        let e = exe().to_string_lossy().to_string();
        let moved = there.as_ref().filter(|s| plan.add && s.is_state_elsewhere());
        if plan.add == there.is_some() && moved.is_none() {
            self.part(plan, what, Ok(false));
            return;
        }
        // (the CLI knows no way to change one, and to take it out would lose what a person set in it)
        if let Some(s) = moved.filter(|s| s.more) {
            self.part(plan, what, Err(format!("{cli} mcp: the server {server} still runs {}. It has settings of yours: put {e} in its place yourself", s.command)));
            return;
        }
        if there.as_ref().is_some_and(|s| !plan.add && !s.ours) {
            self.notes.push(format!("{cli} mcp: the server {server} runs something else than State, left it alone"));
            return;
        }
        let scope: &[&str] = if cli == "claude" { &["--scope", "user"] } else { &[] };
        let (add, remove) = ([&["mcp", "add"], scope, &[server, "--", &e, "mcp", mode]].concat(), [&["mcp", "remove"], scope, &[server]].concat());
        let steps = match (plan.add, moved) {
            (true, None) => vec![add],
            (true, Some(_)) => vec![remove, add],
            (false, _) => vec![remove],
        };
        let done = match on_path(cli) {
            false => 0,
            true if plan.dry => steps.len(),
            true => steps.iter().take_while(|args| run(at.for_cli(Command::new(cli).args(*args)))).count(),
        };
        let by_hand = || steps[done..].iter().map(|args| format!("{cli} {}", args.join(" "))).collect::<Vec<_>>().join(" && ");
        let r = if done == steps.len() { Ok(true) } else { Err(format!("{} the MCP server with: {}", if plan.add { "add" } else { "remove" }, by_hand())) };
        self.part(plan, what, r);
    }
}

/// An MCP server in the config of Claude Code or Codex.
struct Server {
    command: String,
    /// a person set more in it than State does
    more: bool,
    /// it runs State, maybe behind a launcher; else it only has the same name
    ours: bool,
}

fn runs_state(args: &Value, mode: &str) -> bool {
    args.as_array().is_some_and(|a| a.ends_with(&[json!("mcp"), json!(mode)]))
}

impl Server {
    /// State's program where it was before it moved. (`state` without a path is found wherever it
    /// is, and a launcher in front of it is the person's own.)
    fn is_state_elsewhere(&self) -> bool {
        let (it, me) = (Path::new(&self.command), exe());
        it.is_absolute() && it != me && std::fs::canonicalize(it).ok() != std::fs::canonicalize(&me).ok() && (it.file_name() == me.file_name() || it.ends_with("state"))
    }

    fn in_claude(config: &Value, server: &str, mode: &str) -> Option<Server> {
        let s = config["mcpServers"][server].as_object()?;
        let args = s.get("args").unwrap_or(&Value::Null);
        let more = s.iter().any(|(k, v)| !["type", "command", "args"].contains(&k.as_str()) && *v != json!({})) || *args != json!(["mcp", mode]);
        Some(Server { command: s.get("command").and_then(|c| c.as_str()).unwrap_or("").to_string(), more, ours: runs_state(args, mode) })
    }

    /// (Codex writes a table of its own for each server.)
    fn in_codex(toml: &str, server: &str, mode: &str) -> Option<Server> {
        let heads = [format!("[mcp_servers.{server}]"), format!("[mcp_servers.\"{server}\"]")];
        let mut lines = toml.lines().map(str::trim);
        lines.find(|l| heads.iter().any(|h| l.starts_with(h.as_str())))?;
        let own = |l: &&str| !l.starts_with('[');
        let set: Vec<(&str, &str)> = lines.clone().take_while(own).filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
        let command = set.iter().find(|(k, _)| *k == "command").map(|(_, v)| serde_json::from_str(v).unwrap_or(v.trim_matches('\'').to_string())).unwrap_or_default();
        let below = heads.map(|h| h.replace(']', "."));
        let args = set.iter().find(|(k, _)| *k == "args").and_then(|(_, v)| serde_json::from_str::<Value>(&v.replace('\'', "\"")).ok());
        // (a list over several lines is not read)
        let ours = args.as_ref().is_none_or(|a| runs_state(a, mode));
        let more = set.iter().any(|(k, _)| !["command", "args"].contains(k)) || args != Some(json!(["mcp", mode])) || lines.any(|l| below.iter().any(|b| l.starts_with(b.as_str())));
        Some(Server { command, more, ours })
    }
}

/// The settings folders that were wired because a variable named them: `VAR=/folder`, one a line.
fn folders_file() -> PathBuf {
    crate::address::usual_dir().join("agent-folders")
}

fn remembered() -> Vec<(String, PathBuf)> {
    let text = std::fs::read_to_string(folders_file()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('=')).map(|(v, d)| (v.to_string(), PathBuf::from(d))).collect()
}

/// A folder an agent keeps its settings in.
struct Folder {
    at: PathBuf,
    /// the variable that names another folder than the usual one
    var: &'static str,
    named: bool,
}

impl Folder {
    /// The usual one, and the one `var` names in this shell: agents started here read that one, and
    /// those started from a desktop the usual one. Those another shell named to an earlier `state up`
    /// too: they have hooks to put right, or to take out. None: this agent is not on this machine.
    fn of(cli: &str, var: &'static str, usual: &str) -> Vec<Folder> {
        let usual = home().join(usual);
        let named = std::env::var_os(var).filter(|d| !d.is_empty()).map(PathBuf::from).filter(|d| *d != usual);
        let there = usual.exists() || named.is_none() && on_path(cli);
        let named = named.map(|d| std::path::absolute(&d).unwrap_or(d));
        let earlier = remembered().into_iter().filter(|(v, d)| v == var && d.exists() && Some(d) != named.as_ref()).map(|(_, d)| d);
        let others: Vec<Folder> = named.clone().into_iter().chain(earlier).map(|at| Folder { at, var, named: true }).collect();
        there.then_some(Folder { at: usual, var, named: false }).into_iter().chain(others).collect()
    }

    /// For the next `state up` or `state down --unwire`, whose shell may not name this folder.
    fn remember(&self, plan: &Plan) {
        let mut all = remembered();
        let me = (self.var.to_string(), self.at.clone());
        if plan.dry || !self.named || plan.add == all.contains(&me) {
            return;
        }
        all.retain(|f| *f != me && f.1.exists());
        all.extend(plan.add.then_some(me));
        let text: String = all.iter().map(|(v, d)| format!("{v}={}\n", d.display())).collect();
        let _ = if text.is_empty() { std::fs::remove_file(folders_file()) } else { std::fs::write(folders_file(), text) };
    }

    fn for_cli<'a>(&self, c: &'a mut Command) -> &'a mut Command {
        if self.named { c.env(self.var, &self.at) } else { c.env_remove(self.var) }
    }

    fn notes(&self) -> Vec<String> {
        self.named.then(|| format!("in {} ({})", self.at.display(), self.var)).into_iter().collect()
    }
}

/// Every agent program found here: hooks and MCP servers in its global config, for every repository
/// and worktree at once.
pub fn agents(plan: &Plan) -> Vec<Wired> {
    let h = home();
    let app = |a: &str| Path::new("/Applications").join(a).exists();
    let mut out = Vec::new();

    // Claude Code: global hooks in ~/.claude/settings.json, MCP at user scope
    for f in Folder::of("claude", "CLAUDE_CONFIG_DIR", ".claude") {
        let mut w = Wired { name: "Claude Code", notes: f.notes(), ..Default::default() };
        w.part(plan, "hooks", wire_hooks(&f.at.join("settings.json"), "claude", plan));
        let user = read_json(&if f.named { f.at.join(".claude.json") } else { h.join(".claude.json") }).unwrap_or(json!({}));
        for (server, mode, wanted) in [("state", "claude", true), ("state-operator", "operator", plan.operator)] {
            if wanted || !plan.add {
                w.cli_mcp(plan, &f, "claude", server, mode, Server::in_claude(&user, server, mode));
            }
        }
        w.granted(plan, Some(Grant::claude(&f.at)));
        f.remember(plan);
        out.push(w);
    }

    // Codex: global hooks in ~/.codex/hooks.json (approved once in its TUI), MCP in config.toml
    for f in Folder::of("codex", "CODEX_HOME", ".codex") {
        let mut w = Wired { name: "Codex", notes: f.notes(), ..Default::default() };
        let r = wire_hooks(&f.at.join("hooks.json"), "codex", plan);
        if plan.add && !plan.dry && r == Ok(true) {
            w.notes.push("approve the new hooks once in Codex: /hooks".into());
        }
        w.part(plan, "hooks", r);
        // the operator server too, so that a person who runs the agents from Codex hears about them
        let toml = std::fs::read_to_string(f.at.join("config.toml")).unwrap_or_default();
        for (server, mode, wanted) in [("state", "codex", true), ("state-operator", "operator", plan.operator)] {
            if wanted || !plan.add {
                w.cli_mcp(plan, &f, "codex", server, mode, Server::in_codex(&toml, server, mode));
            }
        }
        f.remember(plan);
        out.push(w);
    }

    // Grok Build (formerly Cursor): hooks in ~/.cursor/hooks.json, MCP in ~/.cursor/mcp.json
    if on_path("cursor") || h.join(".cursor").exists() || app("Cursor.app") || app("Grok Build.app") {
        let mut w = Wired { name: "Grok Build", ..Default::default() };
        w.part(plan, "hooks", merge_grok_hooks(&h.join(".cursor/hooks.json"), plan));
        w.part(plan, "MCP", merge_mcp(&h.join(".cursor/mcp.json"), &["mcp", "grok"], plan));
        out.push(w);
    }

    // Antigravity (IDE, 2.0 and CLI share ~/.gemini/config/mcp_config.json)
    if h.join(".gemini/antigravity").exists() || app("Antigravity.app") || on_path("agy") {
        let mut w = Wired { name: "Antigravity", ..Default::default() };
        w.part(plan, "hooks", merge_antigravity_hooks(&h.join(".gemini/config/hooks.json"), plan));
        w.part(plan, "MCP", merge_mcp(&h.join(".gemini/config/mcp_config.json"), &["mcp", "antigravity"], plan));
        w.granted(plan, Grant::antigravity(&h));
        out.push(w);
    }

    // Gemini CLI: hooks and MCP in ~/.gemini/settings.json (the folder is Antigravity's too)
    for f in Folder::of("gemini", "GEMINI_CLI_HOME", "") {
        let settings = f.at.join(".gemini/settings.json");
        if !f.named && !on_path("gemini") && !settings.exists() {
            continue;
        }
        let mut w = Wired { name: "Gemini CLI", notes: f.notes(), ..Default::default() };
        w.part(plan, "hooks", wire_hooks(&settings, "gemini", plan));
        w.part(plan, "MCP", merge_mcp(&settings, &["mcp", "gemini"], plan));
        w.granted(plan, Some(Grant::gemini(settings)));
        f.remember(plan);
        out.push(w);
    }

    // Copilot CLI: hooks in ~/.copilot/hooks, MCP in ~/.copilot/mcp-config.json (an editor's Copilot
    // makes that folder too)
    for f in Folder::of("copilot", "COPILOT_HOME", ".copilot") {
        let hooks = f.at.join("hooks/state.json");
        if !f.named && !on_path("copilot") && !hooks.exists() {
            continue;
        }
        let mut w = Wired { name: "Copilot CLI", notes: f.notes(), ..Default::default() };
        w.part(plan, "hooks", wire_copilot(&hooks, plan));
        let r = merge_server(&f.at.join("mcp-config.json"), &["mcp", "copilot"], json!({"type": "local", "env": {}, "tools": ["*"]}), plan);
        if plan.add && !plan.dry && r == Ok(true) {
            w.notes.push("where nobody can answer (copilot -p), allow State's tools: --allow-tool=state".into());
        }
        w.part(plan, "MCP", r);
        f.remember(plan);
        out.push(w);
    }

    // OpenCode: one plugin in its config folder, which also adds the MCP server
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or(h.join(".config")).join("opencode");
    if on_path("opencode") || config.exists() || h.join(".opencode/bin/opencode").exists() {
        let mut w = Wired { name: "OpenCode", ..Default::default() };
        let r = Plugin::opencode(&config.join("plugins")).put(plan);
        if w.part(plan, "hooks", r.clone()) {
            w.part(plan, "MCP", r);
        }
        out.push(w);
    }

    // Pi: an extension and ~/.pi/agent/mcp.json
    for f in Folder::of("pi", "PI_CODING_AGENT_DIR", ".pi/agent") {
        let mut w = Wired { name: "Pi", notes: f.notes(), ..Default::default() };
        w.part(plan, "hooks", Plugin::pi(&f.at.join("extensions")).put(plan));
        w.part(plan, "MCP", merge_mcp(&f.at.join("mcp.json"), &["mcp", "pi"], plan));
        f.remember(plan);
        out.push(w);
    }

    // Hermes: a plugin that is switched on, and an MCP server, both in ~/.hermes/config.yaml by its CLI
    for f in Folder::of("hermes", "HERMES_HOME", ".hermes") {
        let mut w = Wired { name: "Hermes", notes: f.notes(), ..Default::default() };
        w.hermes(plan, &f);
        f.remember(plan);
        out.push(w);
    }
    out
}

impl Wired {
    /// State has no way to write YAML and keep a person's file as it is: Hermes does it itself.
    fn hermes(&mut self, plan: &Plan, f: &Folder) {
        let yaml = std::fs::read_to_string(f.at.join("config.yaml")).unwrap_or_default();
        let me = exe().to_string_lossy().to_string();
        let ask = |args: &[&str]| match plan.dry || on_path("hermes") && answered(f.for_cli(Command::new("hermes").args(args)), "y\n") {
            true => Ok(true),
            false => Err(format!("do it with: hermes {}", args.join(" "))),
        };
        let plugin = Plugin::hermes(&f.at.join("plugins"));
        let on = listed(&yaml, &["plugins", "enabled"], "state");
        if plan.add {
            let put = plugin.put(plan);
            // (a file of somebody else's under this name is not switched on)
            let enabled = put.and_then(|new| if on { Ok(new) } else { ask(&["plugins", "enable", "state"]) });
            self.part(plan, "hooks", enabled);
        } else {
            let off = if on && plugin.is_there() { ask(&["plugins", "disable", "state"]) } else { Ok(false) };
            self.part(plan, "hooks", plugin.put(plan).and_then(|gone| off.map(|o| o || gone)));
        }
        let there = section(&yaml, &["mcp_servers", "state"]);
        let ours = there.as_ref().is_some_and(|s| s.contains(&me));
        let mcp = match (plan.add, there.is_some()) {
            (true, true) if ours => Ok(false),
            (true, true) => Err(format!("config.yaml has another MCP server named state: put {me} mcp hermes in its place yourself")),
            (true, false) => ask(&["mcp", "add", "state", "--command", &me, "--args", "mcp", "hermes"]),
            (false, _) if ours => ask(&["mcp", "remove", "state"]),
            (false, _) => Ok(false),
        };
        self.part(plan, "MCP", mcp);
    }
}

/// Runs a command that may ask, with that answer typed. One that has not ended after a minute did not
/// work.
fn answered(cmd: &mut Command, answer: &str) -> bool {
    use std::process::Stdio;
    let Ok(mut child) = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let _ = child.stdin.take().map(|mut i| std::io::Write::write_all(&mut i, answer.as_bytes()));
    for _ in 0..600 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => return false,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// What stands below these keys in a block of YAML, one inside the other.
fn section(yaml: &str, keys: &[&str]) -> Option<String> {
    let deep = |l: &str| l.len() - l.trim_start().len();
    let mut text = yaml.to_string();
    for key in keys {
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).collect();
        let level = lines.first().map(|l| deep(l))?;
        let names = [format!("{key}:"), format!("\"{key}\":"), format!("'{key}':")];
        let at = lines.iter().position(|l| deep(l) == level && names.iter().any(|n| l.trim_start().starts_with(n.as_str())))?;
        let same = lines[at].split_once(':').map(|(_, rest)| rest.trim()).unwrap_or("");
        // (a list may stand as deep as its key)
        let below = lines[at + 1..].iter().take_while(|l| deep(l) > level || deep(l) == level && l.trim_start().starts_with("- "));
        text = std::iter::once(same).chain(below.copied()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    }
    Some(text)
}

/// Whether the list below these keys names `item`.
fn listed(yaml: &str, keys: &[&str], item: &str) -> bool {
    let words = section(yaml, keys).unwrap_or_default();
    words.split(['\n', ',', '[', ']']).map(|w| w.trim().trim_start_matches("- ").trim().trim_matches(['"', '\''])).any(|w| w == item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_settings_are_read_without_a_yaml_parser() {
        let yaml = "# mine\nmodel: x\nplugins:\n  disabled: [a]\n  enabled:\n  - calc\n  - 'state' \nmcp_servers:\n  db:\n    command: /x/state\n  state:\n    command: /opt/state\n    args:\n    - mcp\n    - hermes\n  zed: {}\n";
        assert!(listed(yaml, &["plugins", "enabled"], "state") && !listed(yaml, &["plugins", "disabled"], "state"));
        assert!(listed("plugins: \n    enabled: [\"state\", b]\n", &["plugins", "enabled"], "state"));
        assert!(!listed("plugins:\n  enabled: []\nstate: 1\n", &["plugins", "enabled"], "state"));
        assert_eq!(section(yaml, &["mcp_servers", "state"]).as_deref(), Some("    command: /opt/state\n    args:\n    - mcp\n    - hermes"));
        assert!(section(yaml, &["mcp_servers", "other"]).is_none() && section("", &["a"]).is_none());
    }
}
