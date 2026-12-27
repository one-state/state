// Stands in for OpenCode 1 and 2: loads State's plugin and does with it what they do.
const [file, folder, locked] = process.argv.slice(2)
const { default: plugin } = await import(file)
const refusal = (e) => e.message
const texts = (parts) => parts.map((p) => p.text).join("\n")
const said = {}

// version 1: `server()` gives the hooks
{
  const infos = { lead: { id: "lead", directory: folder }, sub: { id: "sub", parentID: "lead", directory: folder } }
  const hooks = await plugin.server({ directory: folder, worktree: folder, client: { session: { get: async ({ path }) => ({ data: infos[path.id] }) } } })
  const config = { mcp: { mine: { type: "local", command: ["x"] } } }
  await hooks.config(config)
  await hooks.event({ event: { type: "session.created", properties: { info: infos.lead } } })
  const ask = async (sessionID, text) => {
    const parts = [{ id: "prt_1", type: "text", text }]
    await hooks["chat.message"]({ sessionID }, { message: { id: "msg_1" }, parts })
    return parts
  }
  const call = async (sessionID, callID, tool, args, result) => {
    const refused = await hooks["tool.execute.before"]({ tool, sessionID, callID }, { args }).then(() => undefined, refusal)
    if (refused) return { refused }
    await hooks["tool.execute.after"]({ tool, sessionID, callID, args }, result)
    return result
  }
  const first = await ask("lead", "Build the login form")
  said.one = {
    mcp: config.mcp,
    first: { text: texts(first), last: { ...first.at(-1), text: "" } },
    refused: (await call("lead", "c1", "write", { filePath: locked, content: "" }, {})).refused,
    shell: await call("lead", "c2", "bash", { command: "ls" }, { title: "", output: "a.ts", metadata: { exit: 0 } }),
    sub: texts(await ask("sub", "Read the auth module")),
  }
  await call("sub", "c3", "read", { filePath: folder + "/a.ts" }, { title: "", output: "x", metadata: {} })
  await hooks.event({ event: { type: "session.idle", properties: { sessionID: "sub" } } })
  await hooks.event({ event: { type: "session.idle", properties: { sessionID: "lead" } } })
}

// version 2: `setup(ctx)` registers them
{
  const on = {}, servers = new Map(), synthetic = []
  let events
  const stream = new Promise((resolve) => (events = resolve))
  const hook = (domain) => ({ hook: async (name, f) => void (on[`${domain}.${name}`] = f) })
  const cleanup = await plugin.setup({
    location: { directory: folder },
    mcp: { transform: async (edit) => edit({ get: (n) => servers.get(n), set: (n, s) => servers.set(n, s) }) },
    session: { ...hook("session"), get: async ({ sessionID }) => ({ id: sessionID, location: { directory: folder } }), synthetic: async (m) => void synthetic.push(m) },
    tool: hook("tool"),
    event: { subscribe: async function* () { yield* await stream } },
  })
  const prompt = { text: "Write the docs" }
  await on["session.prompt"]({ sessionID: "two", prompt })
  const refused = await on["tool.execute.before"]({ sessionID: "two", id: "d1", tool: "write", input: { path: locked } }).then(() => undefined, refusal)
  const after = { sessionID: "two", id: "d2", tool: "shell", input: { command: "ls" }, status: "completed", codemode: true, result: { output: { exitCode: 0, output: "a.ts" }, content: "a.ts" } }
  await on["tool.execute.after"](after)
  const inScript = after.result.content
  await on["tool.execute.after"](Object.assign(after, { id: "d3", codemode: false }))
  said.two = { server: servers.get("state"), prompt: prompt.text, synthetic, refused, inScript, shell: after.result }
  events([{ type: "session.execution.succeeded", data: { sessionID: "somebody else's" } }, { type: "session.deleted", data: { sessionID: "two" } }])
  await new Promise((r) => setTimeout(r, 500))
  cleanup()
}
console.log(JSON.stringify(said))
