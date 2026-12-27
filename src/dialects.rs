//! Agents whose hooks speak another JSON than Claude Code's and Codex's: Antigravity, Grok Build
//! (formerly Cursor), Gemini CLI and Copilot CLI. Their payloads are translated in and the answers
//! back out. And agents that call their tools by other names, also through a plugin of State's own
//! (`plugins.rs`): `in_native_names`.

use crate::engine::Engine;
use crate::fallback::answer;
use crate::hooks::{take_step, text, Answer};
use crate::params::ps;
use serde_json::{json, Value};
use std::sync::Arc;

/// The session a hook payload speaks for, in any dialect; None when State ignores the payload
/// (unreadable, no session, or a session starting with `/`), so that it binds nothing.
pub fn session_of(kind: &str, raw: &[u8]) -> Option<String> {
    let v = serde_json::from_slice::<Value>(raw).ok()?;
    let session = match kind {
        "antigravity" => lead_and_sub(&v).0,
        "grok" | "cursor" => conversation(&v),
        _ => text(&v, "session_id"),
    };
    (!session.is_empty() && !session.starts_with('/')).then(|| session.to_string())
}

/// An Antigravity conversation: the session it belongs to, and itself if that is another one. A
/// subagent names the top-level conversation it works for; a version that does not say so, or a
/// conversation of its own, is its own session.
fn lead_and_sub(v: &Value) -> (&str, Option<&str>) {
    let (own, root) = (text(v, "conversationId"), text(v, "rootConversationId"));
    if own.is_empty() || root.is_empty() || root == own { (own, None) } else { (root, Some(own)) }
}

/// Antigravity (app, IDE and CLI): camelCase payloads keyed by `conversationId`.
pub fn antigravity(engine: &Arc<Engine>, v: &Value, raw_len: usize) -> String {
    let event = text(v, "hookEventName");
    let (session, sub) = lead_and_sub(v);
    let hook = match event {
        // a subagent has a lead, who was told the rest, and its prompt is the lead's: no human's words
        "SessionStart" if sub.is_some() => "SubagentStart",
        "PreInvocation" if sub.is_some() => "Notify",
        // (one that waits for a command in the background goes on)
        "Stop" if sub.is_some() && v["fullyIdle"] != false => "SubagentStop",
        "SessionStart" | "PreToolUse" | "PostToolUse" | "Stop" => event,
        // the first model call of a turn carries the user's request; later ones only pick up news
        "PreInvocation" if v["invocationNum"].as_u64() == Some(0) => "UserPromptSubmit",
        "PreInvocation" => "Notify",
        _ => return answer("antigravity", event).into(),
    };
    let args = &v["toolCall"]["args"];
    let (tool, input) = match text(&v["toolCall"], "name") {
        "" => ("", Value::Null),
        "run_command" => ("Bash", json!({"command": args["CommandLine"]})),
        "read_file" => ("Read", json!({"file_path": args["Path"]})),
        "write_file" => ("Write", json!({"file_path": args["Path"]})),
        "edit_file" => ("Edit", json!({"file_path": args["Path"]})),
        other => (other, args.clone()),
    };
    // a tool's output, when it was sent to us
    let result = v["result"].as_str();
    let native = json!({
        "session_id": session, "agent_id": sub, "cwd": ps(v, "cwd").or(v["workspacePaths"][0].as_str()).unwrap_or(""), "hook_event_name": hook, "prompt": text(v, "lastUserInput"),
        "tool_name": tool, "tool_input": input, "tool_use_id": v["toolCall"]["id"], "transcript_path": text(v, "transcriptPath"),
        "tool_response": ps(v, "error").map(|e| json!({"error": e})),
        // news reaches the model only through PreInvocation and SessionStart, or after a tool whose
        // output was sent to us: everywhere else it waits instead of being marked delivered
        "hold_news": match event {
            "SessionStart" | "PreInvocation" => false,
            "PostToolUse" => result.is_none(),
            _ => true,
        },
    });
    let context = match take_step(engine, "antigravity", &native, raw_len) {
        Err(why) => return json!({"decision": "deny", "reason": why}).to_string(),
        Ok(context) => context,
    };
    match (event, result) {
        ("SessionStart" | "PreInvocation", _) if !context.is_empty() => json!({"injectSteps": [{"systemMessage": {"systemMessage": context}}]}).to_string(),
        // after a tool, news rides along with its output
        ("PostToolUse", Some(result)) if !context.is_empty() => json!({"overwriteResult": format!("{result}\n\n{context}")}).to_string(),
        _ => answer("antigravity", event).into(),
    }
}

/// Grok Build (formerly Cursor), Agents Window hooks: snake_case payloads, camelCase events.
pub fn grok(engine: &Arc<Engine>, v: &Value, raw_len: usize) -> String {
    let event = text(v, "hook_event_name");
    let hook = match event {
        "sessionStart" => "SessionStart",
        "beforeSubmitPrompt" => "UserPromptSubmit",
        "preToolUse" => "PreToolUse",
        "postToolUse" | "afterFileEdit" => "PostToolUse",
        "stop" => "Stop",
        "sessionEnd" => "SessionEnd",
        _ => return answer("grok", event).into(),
    };
    let (tool, input) = match text(v, "tool_name") {
        _ if event == "afterFileEdit" => ("Edit", json!({"file_path": text(v, "file_path")})),
        "Shell" => ("Bash", v["tool_input"].clone()),
        other => (other, v["tool_input"].clone()),
    };
    let native = json!({
        "session_id": conversation(v), "cwd": ps(v, "cwd").or(v["workspace_roots"][0].as_str()).unwrap_or(""), "hook_event_name": hook, "prompt": text(v, "prompt"),
        "tool_name": tool, "tool_input": input, "tool_use_id": v["tool_use_id"], "transcript_path": text(v, "transcript_path"),
        // only sessionStart and postToolUse answers reach the model
        "hold_news": !matches!(event, "sessionStart" | "postToolUse"),
    });
    match (event, take_step(engine, "grok", &native, raw_len)) {
        (_, Err(why)) => json!({"permission": "deny", "agent_message": why, "user_message": why}).to_string(),
        ("sessionStart" | "postToolUse", Ok(context)) if !context.is_empty() => json!({"additional_context": context}).to_string(),
        _ => answer("grok", event).into(),
    }
}

/// Grok Build's session, by either of the names it has had.
fn conversation(v: &Value) -> &str {
    ps(v, "conversation_id").unwrap_or(text(v, "session_id"))
}

/// Gemini CLI: Claude Code's payloads, with events and tools of its own names.
pub fn gemini(engine: &Arc<Engine>, v: &Value, raw_len: usize) -> String {
    let event = text(v, "hook_event_name");
    let hook = match event {
        "SessionStart" | "SessionEnd" => event,
        "BeforeAgent" => "UserPromptSubmit",
        "BeforeTool" => "PreToolUse",
        "AfterTool" => "PostToolUse",
        "AfterAgent" => "Stop",
        _ => return answer("gemini", event).into(),
    };
    let result = &v["tool_response"];
    let output = words_of(&result["llmContent"]);
    let last = last_lines(&output);
    // (it names the exit code of a command that failed, and the process group of each that is over)
    let exit = number_after(last, "Exit Code: ").or((last.contains("Process Group PGID: ") && !last.contains("Signal: ")).then_some(0));
    // a tool that failed: only a refusal of the call is shown before one, so news waits there
    let hears = matches!(event, "SessionStart" | "BeforeAgent" | "AfterTool");
    let native = in_native_names(v, json!({"hook_event_name": hook, "tool_response": ran(output, exit, &result["error"]), "hold_news": !hears}));
    match take_step(engine, "gemini", &native, raw_len) {
        Err(why) => json!({"decision": "deny", "reason": why}).to_string(),
        Ok(context) if hears && !context.is_empty() => json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": context}}).to_string(),
        _ => answer("gemini", event).into(),
    }
}

/// GitHub Copilot CLI: Claude Code's payloads and event names (what it sends to hooks that are
/// configured under those), its own form of a tool's result and of the answer.
pub fn copilot(engine: &Arc<Engine>, v: &Value, raw_len: usize) -> String {
    let event = text(v, "hook_event_name");
    let result = &v["tool_result"];
    let output = words_of(&result["text_result_for_llm"]);
    let exit = number_after(last_lines(&output), "exited with exit code ");
    let failed = json!(ps(result, "result_type").filter(|t| *t != "success"));
    // only these answers reach the model
    let hears = matches!(event, "SessionStart" | "PostToolUse");
    let native = in_native_names(v, json!({"tool_response": ran(output, exit, &failed), "hold_news": !hears}));
    match take_step(engine, "copilot", &native, raw_len) {
        Err(why) => json!({"permissionDecision": "deny", "permissionDecisionReason": why}).to_string(),
        Ok(context) if hears && !context.is_empty() => json!({"additionalContext": context}).to_string(),
        _ => answer("copilot", event).into(),
    }
}

/// OpenCode, Pi and Hermes, through State's own plugin: the native format, with the tools as the
/// agent calls them.
pub fn plugged(engine: &Arc<Engine>, kind: &str, v: &Value, raw_len: usize) -> Answer {
    let mut native = in_native_names(v, json!({}));
    // (Pi says how a command ended only in the words of its error)
    if let Some(exit) = ps(v, "error").and_then(|e| number_after(last_lines(e), "exited with code ")).filter(|_| native["tool_name"] == "Bash") {
        native["error"] = json!(format!("Exit code {exit}\n{}", text(v, "error")));
    }
    take_step(engine, kind, &native, raw_len)
}

/// A payload with its tool under the name and arguments Claude Code has for it, and with `more`.
fn in_native_names(v: &Value, more: Value) -> Value {
    let mut out = v.clone();
    let Some(o) = out.as_object_mut() else { return out };
    if let Some(tool) = ps(v, "tool_name") {
        let (tool, input) = native_call(tool, &v["tool_input"]);
        o.insert("tool_name".into(), json!(tool));
        o.insert("tool_input".into(), input);
    }
    o.extend(more.as_object().cloned().unwrap_or_default());
    out
}

fn native_call(tool: &str, input: &Value) -> (String, Value) {
    // (arguments that came as the JSON text the model wrote)
    let read = input.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()).filter(Value::is_object);
    let input = read.as_ref().unwrap_or(input);
    if let Some(own) = own_tool(tool) {
        return (format!("mcp__state__{own}"), input.clone());
    }
    let file = || ["file_path", "filePath", "path"].iter().find_map(|k| input[*k].as_str()).map(|p| json!({"file_path": p}));
    let patch = || [input, &input["patchText"], &input["patch"], &input["input"]].into_iter().find_map(|t| t.as_str().filter(|t| t.contains("*** Begin Patch")));
    let call = match tool {
        "run_shell_command" | "bash" | "Bash" | "powershell" | "shell" | "terminal" => input["command"].as_str().map(|command| {
            let folder = ["workdir", "dir_path", "directory"].iter().find_map(|k| ps(input, k));
            let command = folder.map(|d| format!("cd {} && {command}", crate::shell::quoted(d))).unwrap_or(command.into());
            let background = ["is_background", "background", "run_in_background"].iter().any(|k| input[*k] == true);
            ("Bash", json!({"command": command, "run_in_background": background}))
        }),
        "write_file" | "write" | "create" => file().map(|f| ("Write", f)),
        // (Copilot's: one tool that also shows a file)
        "str_replace_editor" if input["command"] == "view" => file().map(|f| ("Read", f)),
        "replace" | "edit" | "Edit" | "multiedit" | "str_replace_editor" | "patch" | "apply_patch" => file().map(|f| ("Edit", f)).or_else(|| patch().map(|p| ("apply_patch", json!({"patch": p})))),
        "read_file" | "read" | "view" => file().map(|f| ("Read", f)),
        "grep_search" | "grep" | "rg" | "search_files" => Some(("Grep", input.clone())),
        "glob" => Some(("Glob", input.clone())),
        "list_directory" | "list" | "ls" => Some(("LS", input.clone())),
        "todowrite" | "write_todos" | "todo" | "update_todo" => input["todos"].as_array().map(|all| {
            let item = |t: &Value| {
                let words = ps(t, "content").or(ps(t, "description"));
                json!({"content": words, "status": t["status"]})
            };
            ("TodoWrite", json!({"todos": all.iter().map(item).collect::<Vec<_>>()}))
        }),
        // (`command` in there is no shell command)
        "task" | "subagent" | "delegate_task" => Some(("Agent", json!({"description": input["description"], "prompt": input["prompt"]}))),
        _ => None,
    };
    call.map(|(name, input)| (name.to_string(), input)).unwrap_or_else(|| (tool.to_string(), input.clone()))
}

/// State's own tool behind the name an agent gives the tools of the MCP server `state`:
/// `mcp_state_state_sync` (Gemini CLI, Hermes), `state_state_sync` (OpenCode), `state-state_sync`.
fn own_tool(tool: &str) -> Option<&str> {
    ["mcp__state__", "mcp_state_", "state__", "state_", "state-", "state/"].iter().find_map(|server| tool.strip_prefix(server)).filter(|own| own.starts_with("state_"))
}

/// What a tool answered, in the fields State reads.
fn ran(output: String, exit: Option<i64>, error: &Value) -> Value {
    let error = match error {
        Value::Null => None,
        Value::String(e) => Some(e.clone()),
        e => Some(ps(e, "message").map(str::to_string).unwrap_or(e.to_string())),
    };
    json!({"output": output, "exit_code": exit, "error": error})
}

/// The words of a text, of a part `{text}`, or of a list of those.
fn words_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().map(words_of).collect::<Vec<_>>().join("\n"),
        part => text(part, "text").to_string(),
    }
}

/// Where a tool writes how a command ended, below the command's own output.
fn last_lines(output: &str) -> &str {
    let from = output.trim_end().rmatch_indices('\n').nth(6).map(|(i, _)| i + 1).unwrap_or(0);
    &output[from..]
}

fn number_after(text: &str, words: &str) -> Option<i64> {
    let rest = &text[text.rfind(words)? + words.len()..];
    rest[..rest.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(rest.len())].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_of_every_agent_get_native_names() {
        let patch = "*** Begin Patch\n*** Update File: a.ts\n*** End Patch";
        for (tool, input, want, args) in [
            ("run_shell_command", json!({"command": "npm test", "dir_path": "my web"}), "Bash", json!({"command": "cd 'my web' && npm test", "run_in_background": false})),
            ("terminal", json!({"command": "npm start", "background": true}), "Bash", json!({"command": "npm start", "run_in_background": true})),
            ("replace", json!({"file_path": "/r/a.ts", "old_string": "x"}), "Edit", json!({"file_path": "/r/a.ts"})),
            ("edit", json!({"filePath": "/r/a.ts"}), "Edit", json!({"file_path": "/r/a.ts"})),
            ("write", json!({"path": "a.ts", "content": "*** Begin Patch"}), "Write", json!({"file_path": "a.ts"})),
            ("apply_patch", json!({"patchText": patch}), "apply_patch", json!({"patch": patch})),
            ("Edit", json!(patch), "apply_patch", json!({"patch": patch})),
            ("str_replace_editor", json!({"command": "view", "path": "a.ts"}), "Read", json!({"file_path": "a.ts"})),
            ("str_replace_editor", json!({"command": "create", "path": "a.ts"}), "Edit", json!({"file_path": "a.ts"})),
            ("bash", json!("{\"command\": \"ls\"}"), "Bash", json!({"command": "ls", "run_in_background": false})),
            ("write_todos", json!({"todos": [{"description": "Read", "status": "pending"}]}), "TodoWrite", json!({"todos": [{"content": "Read", "status": "pending"}]})),
            ("task", json!({"description": "d", "prompt": "p", "command": "/review"}), "Agent", json!({"description": "d", "prompt": "p"})),
            ("mcp_state_state_sync", json!({}), "mcp__state__state_sync", json!({})),
            ("state_state_task", json!({}), "mcp__state__state_task", json!({})),
            ("mcp__state__state_tell", json!({}), "mcp__state__state_tell", json!({})),
            ("state_machine", json!({"path": "x"}), "state_machine", json!({"path": "x"})),
            // (one that lacks what the tool needs is left as it is)
            ("write", json!({"content": "x"}), "write", json!({"content": "x"})),
        ] {
            assert_eq!(native_call(tool, &input), (want.to_string(), args), "{tool} {input}");
        }
    }

    #[test]
    fn how_a_command_ended_is_read_from_the_last_lines() {
        let long = format!("Output: Exit Code: 7\n{}ok\nProcess Group PGID: 12", "line\n".repeat(9));
        assert_eq!(number_after(last_lines(&long), "Exit Code: "), None);
        assert_eq!(number_after(last_lines("Output: x\nExit Code: 101\nProcess Group PGID: 9\n"), "Exit Code: "), Some(101));
        assert_eq!(number_after(last_lines("ok\n<exited with exit code 0>"), "exited with exit code "), Some(0));
        assert_eq!(number_after("exited with exit code ", "exited with exit code "), None);
        assert_eq!(words_of(&json!([{"text": "é"}, "b"])), "é\nb");
    }
}
