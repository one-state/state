"""Stands in for Hermes: loads State's plugin and calls its hooks as Hermes does."""
import importlib.util
import json
import sys

file, folder, locked = sys.argv[1:]
spec = importlib.util.spec_from_file_location("state_plugin", file)
plugin = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(plugin)


class Ctx:
    def __init__(self):
        self.hooks, self.fork = {}, ""

    def register_hook(self, name, hook):
        self.hooks[name] = hook

    def session_cwd(self):
        return folder

    def fork_origin(self):
        return self.fork


ctx = Ctx()
plugin.register(ctx)


def send(name, **about):
    return ctx.hooks[name](task_id="t", telemetry_schema_version=1, **about)


said = {}
ctx.fork = "background_review"
said["fork"] = send("pre_llm_call", session_id="h-0", user_message="Review yourself", is_first_turn=True)
ctx.fork = ""
said["first"] = send("pre_llm_call", session_id="h-1", user_message=[{"type": "text", "text": "Build the login form"}], is_first_turn=True)
said["refused"] = send("pre_tool_call", tool_name="write_file", args={"path": locked, "content": ""}, session_id="h-1", tool_call_id="c1")
said["free"] = send("pre_tool_call", tool_name="terminal", args={"command": "ls"}, session_id="h-1", tool_call_id="c2")
result = json.dumps({"output": "a.ts", "exit_code": 0, "error": None})
said["shell"] = send("transform_tool_result", tool_name="terminal", args={"command": "ls"}, result=result, session_id="h-1", tool_call_id="c2", status="ok")
send("subagent_start", parent_session_id="h-1", child_session_id="h-2", child_role="leaf", child_goal="Read")
said["sub"] = send("pre_llm_call", session_id="h-2", user_message="Read the auth module", is_first_turn=True)
send("on_session_end", session_id="h-2", completed=True)
send("subagent_stop", parent_session_id="h-1", child_session_id="h-2", child_status="completed")
send("on_session_end", session_id="h-1", completed=True)
send("on_session_finalize", session_id="h-1", platform="cli")
print(json.dumps(said))
