// State (https://github.com/one-state/state): what Pi does goes to the State daemon on this machine,
// and news of the other agents comes back. Written by `state up`, which overwrites changes made
// here; taken out by `state down --unwire`. With no daemon, Pi works as if it were not there.
import { spawn } from "node:child_process"

const HOOK = ["state-hook", "pi"]
const WAIT = 2500

/** What State answered: words for the agent's context, or why the call is refused. */
function read(out) {
  try {
    const said = JSON.parse(out).hookSpecificOutput
    return { news: said.additionalContext || "", refused: said.permissionDecision === "deny" ? said.permissionDecisionReason : "" }
  } catch {
    return { news: "", refused: "" }
  }
}

function tell(ctx, hook_event_name, more) {
  return new Promise((done) => {
    let out = ""
    const end = () => done(read(out))
    try {
      const payload = { session_id: ctx.sessionManager.getSessionId(), cwd: ctx.cwd, hook_event_name, ...more }
      const hook = spawn(HOOK[0], HOOK.slice(1), { stdio: ["pipe", "pipe", "ignore"] })
      const late = setTimeout(() => (hook.kill(), end()), WAIT)
      hook.on("error", () => (clearTimeout(late), end()))
      hook.on("close", () => (clearTimeout(late), end()))
      hook.stdin.on("error", () => {})
      hook.stdout.setEncoding("utf8").on("data", (text) => (out += text))
      hook.stdin.end(JSON.stringify(payload))
    } catch {
      end()
    }
  })
}

const tail = (text) => (text.length > 60000 ? text.slice(-60000) : text)

/** (An error in a handler of `tool_call` would refuse the call: whatever goes wrong, Pi goes on.) */
const safely = (handler) => async (event, ctx) => {
  try {
    return await handler(event, ctx)
  } catch {}
}

export default function (pi) {
  let began = false
  pi.on("session_start", () => {
    began = false
  })
  pi.on("before_agent_start", safely(async (event, ctx) => {
    const news = []
    if (!began) news.push((await tell(ctx, "SessionStart")).news)
    began = true
    const asked = event.messageType !== "custom"
    news.push((await tell(ctx, asked ? "UserPromptSubmit" : "Notify", asked ? { prompt: event.prompt } : {})).news)
    const content = news.filter(Boolean).join("\n")
    if (content) return { message: { customType: "state", content, display: false } }
  }))
  pi.on("tool_call", safely(async (event, ctx) => {
    const { refused } = await tell(ctx, "PreToolUse", { tool_name: event.toolName, tool_input: event.input, tool_use_id: event.toolCallId, hold_news: true })
    if (refused) return { block: true, reason: refused }
  }))
  pi.on("tool_result", safely(async (event, ctx) => {
    const text = tail(event.content.filter((c) => c.type === "text").map((c) => c.text).join("\n"))
    const about = { tool_name: event.toolName, tool_input: event.input, tool_use_id: event.toolCallId }
    // (a call that another tool made: its result goes to that tool, not to the model)
    const hold_news = Boolean(event.parentToolCallId)
    const { news } = event.isError
      ? await tell(ctx, "PostToolUseFailure", { ...about, error: text || "error", hold_news })
      : await tell(ctx, "PostToolUse", { ...about, tool_response: { output: text, ...(event.toolName === "bash" && { exit_code: 0 }) }, hold_news })
    if (news) return { content: [...event.content, { type: "text", text: news }], structuredContent: event.structuredContent }
  }))
  pi.on("agent_settled", safely((_, ctx) => tell(ctx, "Stop").then(() => undefined)))
  pi.on("session_shutdown", safely(async (event, ctx) => {
    if (began && event.reason !== "reload") await tell(ctx, "SessionEnd")
  }))
}
