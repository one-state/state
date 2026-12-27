//! Whether an agent program lets its agents call State's own tools. Claude Code, Antigravity and
//! Gemini CLI ask the person before every call of an MCP tool, and refuse it where nobody can answer
//! (`claude -p`, `agy -p`, `gemini -p`): the agents then get State's news and can say nothing back. `state up` asks once, in a
//! terminal, and puts the answer into the program's own settings; `state down --unwire` takes it out.
//!
//! Only a person says yes: a script, or an agent's shell, is told what is missing and changes nothing.

use crate::wiring::{on_path, read_json, write_json, Plan};
use serde_json::{json, Value};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

/// Every tool there is: no rule about MCP servers, and not State's to touch.
const EVERYTHING: &str = "*";

/// The settings of one agent program that say which tools its agents may use.
pub struct Grant {
    who: &'static str,
    /// how it is run where nobody can answer
    headless: &'static str,
    pub file: PathBuf,
    /// allows State's tools and nothing else
    rule: &'static str,
    /// other rules that cover all of State's tools, in `allow`
    also: &'static [&'static str],
    /// those that cover the tools of every server
    every_server: &'static str,
    /// a setting with which it asks about nothing
    never_asks: (&'static str, &'static str),
    /// it has no such rules: the server's own entry says whether its tools are trusted
    on_the_server: bool,
}

#[derive(Debug, PartialEq)]
enum Standing {
    Allowed,
    Asks,
    /// the rules that stand before any that allows, each with its list
    Barred(Vec<(&'static str, String)>),
}

impl Grant {
    pub fn claude(folder: &Path) -> Grant {
        Grant { who: "Claude Code", headless: "claude -p", file: folder.join("settings.json"), rule: "mcp__state__*", also: &["mcp__state"], every_server: "mcp__*", never_asks: ("/permissions/defaultMode", "bypassPermissions"), on_the_server: false }
    }

    /// The CLI's: the app keeps its own in Settings > Permissions, where only a person gets.
    pub fn antigravity(home: &Path) -> Option<Grant> {
        let folder = home.join(".gemini/antigravity-cli");
        (folder.exists() || on_path("agy")).then(|| Grant { who: "Antigravity's CLI", headless: "agy -p", file: folder.join("settings.json"), rule: "mcp(state/*)", also: &["mcp(*)"], every_server: "mcp(*)", never_asks: ("/toolPermission", "always-proceed"), on_the_server: false })
    }

    pub fn gemini(file: PathBuf) -> Grant {
        Grant { who: "Gemini CLI", headless: "gemini -p", file, rule: "trust", also: &[], every_server: "", never_asks: ("", ""), on_the_server: true }
    }

    fn standing(&self, settings: &Value) -> Standing {
        if self.on_the_server {
            return if settings["mcpServers"]["state"]["trust"] == true { Standing::Allowed } else { Standing::Asks };
        }
        let rules = |list: &str| settings["permissions"][list].as_array().into_iter().flatten().filter_map(|r| r.as_str()).map(str::trim).collect::<Vec<_>>();
        let ours = |r: &&str| *r == self.rule || self.also.contains(r);
        let bars = |r: &&str| ours(r) || *r == self.every_server || *r == EVERYTHING;
        let barred: Vec<_> = ["deny", "ask"].into_iter().flat_map(|list| rules(list).into_iter().filter(bars).map(move |r| (list, r.to_string()))).collect();
        if !barred.is_empty() {
            return Standing::Barred(barred);
        }
        let (setting, value) = self.never_asks;
        let never_asks = settings.pointer(setting).and_then(|v| v.as_str()) == Some(value);
        if never_asks || rules("allow").iter().any(ours) { Standing::Allowed } else { Standing::Asks }
    }

    fn now(&self) -> Result<Standing, String> {
        read_json(&self.file).map(|s| self.standing(&s))
    }

    fn at(&self) -> String {
        let home = std::env::var("HOME").unwrap_or_default();
        self.file.strip_prefix(&home).ok().filter(|_| !home.is_empty()).map(|p| format!("~/{}", p.display())).unwrap_or(self.file.display().to_string())
    }

    fn as_written(&self) -> String {
        if self.on_the_server { "\"trust\": true in mcpServers.state".into() } else { format!("\"{}\" in permissions.allow", self.rule) }
    }

    /// What a person should know of it, if State's tools are not simply allowed.
    pub fn note(&self) -> Option<String> {
        let (by_hand, at) = (self.as_written(), self.at());
        match self.now() {
            Ok(Standing::Allowed) => None,
            Ok(Standing::Asks) => Some(format!("asks you before every call of State's tools, and refuses them where nobody can answer ({}). To allow them: `state up` in a terminal, or {by_hand} of {at}", self.headless)),
            Ok(Standing::Barred(rules)) => Some(format!("State's tools are held back by {} in {at}. News still comes, but its agents cannot answer. To allow them: `state up` in a terminal, or take that out and put {by_hand}", named(&rules))),
            Err(e) => Some(format!("{e}: to allow State's tools, put {by_hand} there yourself")),
        }
    }

    /// Asks the person, once: a no is remembered. What was done, or None if there was nothing to ask.
    pub fn ask(&self, answers: &mut dyn BufRead, out: &mut dyn Write) -> Option<Result<String, String>> {
        let standing = self.now().ok()?;
        if standing == Standing::Allowed || said(&self.file)["no"] == true {
            return None;
        }
        let at = self.at();
        let (question, usual) = match &standing {
            // (it holds back far more than State: a person takes it out, or nobody)
            Standing::Barred(rules) if rules.iter().any(|(_, r)| r == EVERYTHING) => return None,
            Standing::Barred(rules) => {
                let others = if rules.iter().any(|(_, r)| r == self.every_server) { " That is about every MCP server: the others then follow the rest of your rules." } else { "" };
                (format!("{} holds State's tools back: {} in {at}.\nTake that out and allow State's tools?{others} [y/N] ", self.who, named(rules)), false)
            }
            _ => (format!("{} asks you before every call of State's tools, and refuses them where nobody can answer ({}).\nAllow State's tools from now on? ({} in {at}) [Y/n] ", self.who, self.headless, if self.on_the_server { self.as_written() } else { format!("\"{}\"", self.rule) }), true),
        };
        let _ = write!(out, "\n{question}");
        let _ = out.flush();
        let mut line = String::new();
        // (a terminal that closes has answered nothing)
        if answers.read_line(&mut line).unwrap_or(0) == 0 {
            let _ = writeln!(out);
            return None;
        }
        let yes = match line.trim().to_lowercase().as_str() {
            "" => usual,
            a => matches!(a, "y" | "yes"),
        };
        if !yes {
            remember(&self.file, Some(json!({"no": true})));
            return Some(Ok(format!("{}: left as it is. `state status` says how to change it.", self.who)));
        }
        Some(self.allow().map(|()| format!("{}: State's tools are allowed.", self.who)))
    }

    fn allow(&self) -> Result<(), String> {
        let mut settings = read_json(&self.file)?;
        if self.on_the_server {
            // (it goes with the server's entry when State is taken out)
            settings["mcpServers"]["state"]["trust"] = json!(true);
            return write_json(&self.file, &settings, &Plan { add: true, dry: false, operator: false });
        }
        let was = settings["permissions"].clone();
        let odd = || format!("{} has permissions in a form State does not know, left it alone", self.at());
        if !(was.is_null() || was.is_object()) || ["allow", "ask", "deny"].iter().any(|l| !(was[l].is_null() || was[l].is_array())) {
            return Err(odd());
        }
        let mut now = if was.is_null() { json!({}) } else { was.clone() };
        if let Standing::Barred(rules) = self.standing(&settings) {
            for (list, rule) in rules {
                now[list].as_array_mut().ok_or_else(odd)?.retain(|r| r.as_str().map(str::trim) != Some(&rule));
            }
        }
        if now["allow"].is_null() {
            now["allow"] = json!([]);
        }
        now["allow"].as_array_mut().ok_or_else(odd)?.push(json!(self.rule));
        // (Value's index put nulls where it only looked)
        now.as_object_mut().ok_or_else(odd)?.retain(|_, v| !v.is_null());
        settings["permissions"] = now.clone();
        write_json(&self.file, &settings, &Plan { add: true, dry: false, operator: false })?;
        remember(&self.file, Some(json!({"was": was, "now": now, "rule": self.rule})));
        Ok(())
    }
}

/// `"mcp(*)" in permissions.deny`
fn named(rules: &[(&str, String)]) -> String {
    rules.iter().map(|(list, r)| format!("\"{r}\" in permissions.{list}")).collect::<Vec<_>>().join(" and ")
}

/// Takes out what a person's yes put in. Rules that were taken out for it come back, unless the
/// person has changed them since. Whether the file changed.
pub fn take_back(file: &Path, plan: &Plan) -> Result<bool, String> {
    let said = said(file);
    let Some(rule) = said["rule"].as_str() else {
        remember(file, None);
        return Ok(false);
    };
    let mut settings = read_json(file)?;
    let changed = if settings["permissions"] == said["now"] {
        settings["permissions"] = said["was"].clone();
        true
    } else if let Some(allow) = settings["permissions"]["allow"].as_array_mut() {
        let before = allow.len();
        allow.retain(|r| r.as_str() != Some(rule));
        allow.len() != before
    } else {
        false
    };
    if let Some(o) = settings.as_object_mut().filter(|o| o.get("permissions").is_some_and(|p| p.is_null())) {
        o.remove("permissions");
    }
    if changed {
        write_json(file, &settings, plan)?;
    }
    remember(file, None);
    Ok(changed)
}

/// Whether a person sits at this command and can be asked.
pub fn someone_answers() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && crate::localauth::inside_agent().is_none()
}

/// What was answered, by settings file.
fn answers_file() -> PathBuf {
    crate::address::usual_dir().join("agent-permissions.json")
}

fn said(file: &Path) -> Value {
    read_json(&answers_file()).unwrap_or_default()[file.to_string_lossy().as_ref()].clone()
}

fn remember(file: &Path, what: Option<Value>) {
    let (at, key) = (answers_file(), file.to_string_lossy().to_string());
    let Ok(mut all) = read_json(&at) else { return };
    let Some(map) = all.as_object_mut() else { return };
    let changed = match what {
        Some(w) => map.insert(key, w.clone()) != Some(w),
        None => map.remove(&key).is_some(),
    };
    if !changed {
        return;
    }
    let _ = match map.is_empty() {
        true => std::fs::remove_file(&at),
        false => std::fs::create_dir_all(crate::address::usual_dir()).and_then(|()| std::fs::write(&at, format!("{all:#}\n"))),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(folder: &Path) -> [Grant; 2] {
        std::fs::create_dir_all(folder.join(".gemini/antigravity-cli")).unwrap();
        [Grant::claude(folder), Grant::antigravity(folder).unwrap()]
    }

    #[test]
    fn a_rule_that_refuses_stands_before_one_that_allows() {
        let [claude, agy] = at(&crate::scratch::dir("grants"));
        let p = |v: Value| json!({"permissions": v});
        for (g, settings, want) in [
            (&claude, json!({}), Standing::Asks),
            (&claude, p(json!({"allow": ["Bash(ls:*)", "mcp__state-operator__*"]})), Standing::Asks),
            (&claude, p(json!({"allow": ["mcp__state"]})), Standing::Allowed),
            (&claude, p(json!({"allow": ["mcp__state__*"], "deny": ["mcp__github__*"]})), Standing::Allowed),
            // (Claude Code itself skips an allow rule for every server)
            (&claude, p(json!({"allow": ["mcp__*"]})), Standing::Asks),
            (&claude, p(json!({"defaultMode": "bypassPermissions"})), Standing::Allowed),
            (&claude, p(json!({"allow": ["mcp__state__*"], "ask": ["mcp__*"]})), Standing::Barred(vec![("ask", "mcp__*".into())])),
            (&agy, json!({}), Standing::Asks),
            (&agy, p(json!({"allow": ["mcp(*)"]})), Standing::Allowed),
            (&agy, json!({"toolPermission": "always-proceed"}), Standing::Allowed),
            (&agy, json!({"toolPermission": "always-proceed", "permissions": {"deny": ["mcp(*)"]}}), Standing::Barred(vec![("deny", "mcp(*)".into())])),
            // one tool held back on purpose is the person's choice
            (&agy, p(json!({"allow": ["mcp(state/*)"], "deny": ["mcp(state/state_tell)"]})), Standing::Allowed),
        ] {
            assert_eq!(g.standing(&settings), want, "{} {settings}", g.who);
        }
    }
}
