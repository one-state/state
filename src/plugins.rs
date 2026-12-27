//! State's own plugins for the agents that have no hooks a command can take: OpenCode, Pi and
//! Hermes load code instead. Each is a small file that hands what happens to `state-hook` and gives
//! the answer to the model. `state up` writes it, with the path of that program in it; `state down
//! --unwire` deletes it. A file of that name that State did not write is left alone.

use crate::daemon::exe;
use crate::wiring::Plan;
use serde_json::json;
use std::path::{Path, PathBuf};

/// In each of these files, near its top: State wrote it.
const MARK: &str = "State (https://github.com/one-state/state)";

/// The files of one plugin, each with its text.
pub struct Plugin(Vec<(PathBuf, String)>);

impl Plugin {
    /// `folder`: where OpenCode looks for plugins.
    pub fn opencode(folder: &Path) -> Plugin {
        let text = include_str!("plugins/opencode.js").replace(r#"["state", "mcp", "opencode"]"#, &json!([exe().to_string_lossy(), "mcp", "opencode"]).to_string());
        Plugin(vec![(folder.join("state.js"), with_hook(&text, "opencode"))])
    }

    /// `folder`: Pi's extensions.
    pub fn pi(folder: &Path) -> Plugin {
        Plugin(vec![(folder.join("state.js"), with_hook(include_str!("plugins/pi.js"), "pi"))])
    }

    /// `folder`: Hermes's plugins.
    pub fn hermes(folder: &Path) -> Plugin {
        let own = folder.join("state");
        let manifest = include_str!("plugins/hermes/plugin.yaml").replace("version: 1.0.0", concat!("version: ", env!("CARGO_PKG_VERSION")));
        Plugin(vec![(own.join("plugin.yaml"), manifest), (own.join("__init__.py"), with_hook(include_str!("plugins/hermes/__init__.py"), "hermes"))])
    }

    /// Whether it is there, by this version of State or an earlier one.
    pub fn is_there(&self) -> bool {
        self.0.iter().any(|(at, _)| std::fs::read_to_string(at).is_ok_and(|t| t.contains(MARK)))
    }

    /// Writes it, or deletes it. Whether anything changed.
    pub fn put(&self, plan: &Plan) -> Result<bool, String> {
        let now: Vec<Option<String>> = self.0.iter().map(|(at, _)| now(at)).collect::<Result<_, _>>()?;
        if plan.add {
            let new = self.0.iter().zip(&now).filter(|((_, text), now)| now.as_ref() != Some(text)).map(|(file, _)| file).collect::<Vec<_>>();
            if !plan.dry {
                new.iter().try_for_each(|(at, text)| write(at, text).map_err(|e| format!("cannot write {}: {e}", at.display())))?;
            }
            return Ok(!new.is_empty());
        }
        let ours = || self.0.iter().zip(&now).filter(|(_, now)| now.is_some()).map(|((at, _), _)| at);
        if !plan.dry {
            for at in ours() {
                std::fs::remove_file(at).map_err(|e| format!("cannot delete {}: {e}", at.display()))?;
                // (Hermes's plugin has a folder of its own, where Python left what it compiled)
                if let Some(folder) = at.parent().filter(|f| f.ends_with("state")) {
                    let _ = std::fs::remove_dir_all(folder.join("__pycache__"));
                    let _ = std::fs::remove_dir(folder);
                }
            }
        }
        Ok(ours().next().is_some())
    }
}

/// The file as State left it; None when there is none.
fn now(at: &Path) -> Result<Option<String>, String> {
    match std::fs::read(at) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} cannot be read ({e}), left it alone", at.display())),
        Ok(b) => match String::from_utf8(b).ok().filter(|t| t.trim().is_empty() || t.contains(MARK)) {
            Some(t) => Ok(Some(t)),
            None => Err(format!("{} is not State's, left it alone", at.display())),
        },
    }
}

/// Whole or not at all: an agent that starts now reads it.
fn write(at: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(at.parent().unwrap_or(Path::new(".")))?;
    let half = at.with_extension("state-new");
    std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, at)).inspect_err(|_| drop(std::fs::remove_file(&half)))
}

/// The plugin's text with the program it starts: `state-hook KIND`, or `state hook KIND`.
fn with_hook(text: &str, kind: &str) -> String {
    let hook = exe().with_file_name("state-hook");
    let argv = if hook.exists() { json!([hook.to_string_lossy(), kind]) } else { json!([exe().to_string_lossy(), "hook", kind]) };
    text.replace(&format!(r#"["state-hook", "{kind}"]"#), &argv.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_is_written_whole_and_only_states_own_is_touched() {
        let dir = crate::scratch::dir("plugins");
        let plan = |add, dry| Plan { add, dry, operator: false };
        for p in [Plugin::opencode(&dir.join("oc")), Plugin::pi(&dir.join("pi")), Plugin::hermes(&dir.join("hermes"))] {
            assert_eq!((p.put(&plan(true, true)), p.is_there()), (Ok(true), false));
            assert_eq!((p.put(&plan(true, false)), p.is_there(), p.put(&plan(true, false))), (Ok(true), true, Ok(false)));
            for (at, _) in &p.0 {
                let text = std::fs::read_to_string(at).unwrap();
                assert!(text.contains(MARK) && !text.contains(r#"["state-hook""#) && !text.contains(r#"["state", "mcp""#), "{text}");
            }
            // an older one is brought up to date
            std::fs::write(&p.0[0].0, format!("// {MARK}\n")).unwrap();
            assert_eq!((p.put(&plan(true, false)), p.put(&plan(true, false))), (Ok(true), Ok(false)));
            assert_eq!((p.put(&plan(false, false)), p.is_there(), p.put(&plan(false, false))), (Ok(true), false, Ok(false)));
            // somebody else's
            std::fs::create_dir_all(p.0[0].0.parent().unwrap()).unwrap();
            std::fs::write(&p.0[0].0, "mine").unwrap();
            assert!(p.put(&plan(true, false)).is_err() && p.put(&plan(false, false)).is_err());
            assert_eq!(std::fs::read_to_string(&p.0[0].0).unwrap(), "mine");
        }
        assert!(!dir.join("hermes/state/__init__.py").exists());
    }
}
