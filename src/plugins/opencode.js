// State (https://github.com/one-state/state): what OpenCode does goes to the State daemon on this
// machine, and news of the other agents comes back. Written by `state up`, which overwrites changes
// made here; taken out by `state down --unwire`. With no daemon, OpenCode works as if it were not there.
import { spawn, spawnSync } from "node:child_process"

const HOOK = ["state-hook", "opencode"]
const SERVER = ["state", "mcp", "opencode"]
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

function tell(payload) {
  return new Promise((done) => {
    let out = ""
    const end = () => done(read(out))
    try {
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

/** The last word of a turn: OpenCode may exit right after it, so it is waited for. */
function tellNow(payload) {
  try {
    spawnSync(HOOK[0], HOOK.slice(1), { input: JSON.stringify(payload), stdio: ["pipe", "ignore", "ignore"], timeout: WAIT })
  } catch {}
}

const tail = (text) => (typeof text === "string" && text.length > 60000 ? text.slice(-60000) : text)

/** The sessions of one folder: a subagent is a session of its own that names the one it works for. */
function sessions(folder, look) {
  const known = new Map()
  const learn = (info) => {
    if (info?.id) known.set(info.id, { began: known.get(info.id)?.began, parent: info.parentID, cwd: info.location?.directory || info.directory || folder })
  }
  const find = async (id) => {
    if (!known.has(id)) learn({ id, ...(await look(id).catch(() => undefined)) })
    return known.get(id)
  }
  const step = async (id, hook_event_name, more) => {
    const { cwd, parent } = await find(id)
    let lead = parent
    for (let up = 0; lead && up < 8; up++) {
      const next = (await find(lead)).parent
      if (!next) break
      lead = next
    }
    return { session_id: lead || id, ...(lead && { agent_id: id }), cwd, hook_event_name, ...more }
  }
  return {
    learn,
    /** Its human wrote (to a subagent: its lead did). What the agent should know now. */
    async prompt(id, prompt) {
      const at = await find(id)
      const began = at.began
      at.began = true
      const events = at.parent ? [began ? "Notify" : "SubagentStart"] : began ? ["UserPromptSubmit"] : ["SessionStart", "UserPromptSubmit"]
      const news = []
      for (const event of events) news.push((await tell(await step(id, event, event === "UserPromptSubmit" ? { prompt } : {}))).news)
      return news.filter(Boolean).join("\n")
    },
    async before(id, call, tool, input) {
      const { refused } = await tell(await step(id, "PreToolUse", { tool_name: tool, tool_input: input, tool_use_id: call, hold_news: true }))
      if (refused) throw new Refused(refused)
    },
    async after(id, call, tool, input, response, hold) {
      const event = response.error ? "PostToolUseFailure" : "PostToolUse"
      return (await tell(await step(id, event, { tool_name: tool, tool_input: input, tool_use_id: call, tool_response: response, error: response.error, hold_news: hold }))).news
    },
    async over(id, deleted) {
      const at = known.get(id)
      if (!at?.began) return
      if (!at.parent) tellNow(await step(id, deleted ? "SessionEnd" : "Stop"))
      else if (!deleted) tellNow(await step(id, "SubagentStop"))
      if (deleted) known.delete(id)
    },
  }
}

class Refused extends Error {}

/** Only a refusal by State stops anything: what goes wrong in here is not OpenCode's problem. */
const safely = (hook) => async (...args) => {
  try {
    return await hook(...args)
  } catch (e) {
    if (e instanceof Refused) throw e
  }
}

/** OpenCode 1. */
async function server({ client, directory }) {
  const all = sessions(directory, async (id) => (await client.session.get({ path: { id } })).data)
  return {
    config: safely(async (config) => {
      config.mcp ??= {}
      config.mcp.state ??= { type: "local", command: SERVER, enabled: true }
    }),
    event: safely(async ({ event }) => {
      const about = event.properties || {}
      if (event.type === "session.created" || event.type === "session.updated") all.learn(about.info)
      else if (event.type === "session.idle") await all.over(about.sessionID, false)
      else if (event.type === "session.deleted") await all.over(about.info?.id, true)
    }),
    "chat.message": safely(async ({ sessionID }, { message, parts }) => {
      const texts = parts.filter((p) => p.type === "text")
      const news = await all.prompt(sessionID, texts.filter((p) => !p.synthetic).map((p) => p.text).join("\n"))
      // (parts are kept in the order of their ids)
      const last = parts.map((p) => p.id).sort().pop() || "prt_"
      if (news) parts.push({ id: `${last}state`, sessionID, messageID: message.id, type: "text", text: news, synthetic: true })
    }),
    "tool.execute.before": safely(({ sessionID, callID, tool }, { args }) => all.before(sessionID, callID, tool, args)),
    "tool.execute.after": safely(async ({ sessionID, callID, tool, args }, result) => {
      const response = { output: tail(result.output), exit_code: result.metadata?.exit }
      const news = await all.after(sessionID, callID, tool, args, response, false)
      if (!news) return
      if (Array.isArray(result.content)) result.content.push({ type: "text", text: news })
      else result.output = `${result.output ?? ""}\n\n${news}`
    }),
  }
}

/** OpenCode 2. */
async function setup(ctx) {
  const all = sessions(ctx.location?.directory || process.cwd(), (id) => ctx.session.get({ sessionID: id }))
  const wire = async (register) => {
    try {
      await register()
    } catch {}
  }
  await wire(() => ctx.mcp.transform((servers) => servers.get("state") || servers.set("state", { type: "local", command: SERVER })))
  await wire(() =>
    ctx.session.hook("prompt", safely(async (event) => {
      const { sessionID, prompt } = event
      const news = await all.prompt(sessionID, prompt.text)
      if (!news) return
      try {
        await ctx.session.synthetic({ sessionID, text: news, description: "News from State", resume: false })
      } catch {
        prompt.text += `\n\n${news}`
      }
    })),
  )
  await wire(() => ctx.tool.hook("execute.before", safely((event) => all.before(event.sessionID, event.id, event.tool, event.input))))
  await wire(() =>
    ctx.tool.hook("execute.after", safely(async (event) => {
      const { sessionID, id, tool, input, codemode } = event
      if (event.status === "error") return void (await all.after(sessionID, id, tool, input, { error: event.error?.message || "error" }, true))
      const { output, content } = event.result
      const text = typeof content === "string" ? content : Array.isArray(content) ? content.filter((c) => c.type === "text").map((c) => c.text).join("\n") : undefined
      const response = { output: tail(output?.output ?? text), exit_code: output?.exitCode ?? undefined, backgroundTaskId: output?.shellID }
      // (a call that a script made: its result goes to the script, not to the model)
      const news = await all.after(sessionID, id, tool, input, response, codemode === true)
      if (!news) return
      const before = Array.isArray(content) ? content : [{ type: "text", text: text ?? (typeof output === "string" ? output : JSON.stringify(output ?? "")) }]
      event.result = { ...event.result, content: [...before, { type: "text", text: news }] }
    })),
  )
  const closing = new AbortController()
  void wire(async () => {
    const types = ["session.execution.succeeded", "session.execution.failed", "session.execution.interrupted", "session.deleted"]
    for await (const event of ctx.event.subscribe({ types, signal: closing.signal })) await safely(all.over)((event.data || event.properties)?.sessionID, event.type === "session.deleted")
  })
  return () => closing.abort()
}

export default { id: "state", server, setup }
