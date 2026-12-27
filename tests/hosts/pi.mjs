// Stands in for Pi: loads State's extension and sends it the events of one session.
const [file, folder, locked] = process.argv.slice(2)
const { default: extension } = await import(file)
const on = {}
extension({ on: (name, f) => (on[name] = f) })
const ctx = { cwd: folder, sessionManager: { getSessionId: () => "pi-1" } }
const send = (name, event = {}) => on[name](event, ctx)
const words = (text) => [{ type: "text", text }]
const said = {}
await send("session_start", { reason: "startup" })
said.first = await send("before_agent_start", { messageType: "user", prompt: "Build the login form" })
said.refused = await send("tool_call", { toolName: "write", toolCallId: "c1", input: { path: locked, content: "" } })
said.free = (await send("tool_call", { toolName: "bash", toolCallId: "c2", input: { command: "ls" } })) ?? null
said.nested = (await send("tool_result", { toolName: "bash", toolCallId: "c3", parentToolCallId: "c2", input: { command: "ls" }, content: words("a.ts"), isError: false })) ?? null
said.shell = await send("tool_result", { toolName: "bash", toolCallId: "c2", input: { command: "ls" }, content: words("a.ts"), structuredContent: { exit_code: 0 }, isError: false })
await send("tool_result", { toolName: "bash", toolCallId: "c4", input: { command: "npm test" }, content: words("1 failed\n\nCommand exited with code 1"), isError: true })
await send("agent_settled")
await send("session_shutdown", { reason: "quit" })
console.log(JSON.stringify(said))
