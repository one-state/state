"""State (https://github.com/one-state/state): what Hermes does goes to the State daemon on this
machine, and news of the other agents comes back. Written by `state up`, which overwrites changes
made here; taken out by `state down --unwire`. With no daemon, Hermes works as if it were not there."""

import functools
import json
import os
import subprocess

HOOK = ["state-hook", "hermes"]
WAIT = 2.5


def tell(payload):
    """What State answered: (words for the agent's context, why the call is refused)."""
    try:
        text = json.dumps(payload, default=str)
        ran = subprocess.run(HOOK, input=text, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", timeout=WAIT)
        said = json.loads(ran.stdout)["hookSpecificOutput"]
        refused = said.get("permissionDecisionReason") if said.get("permissionDecision") == "deny" else None
        return said.get("additionalContext") or "", refused
    except Exception:
        return "", None


def safely(hook):
    """(An error in `pre_tool_call` would refuse the call: whatever goes wrong, Hermes goes on.)"""

    @functools.wraps(hook)
    def call(**about):
        try:
            return hook(**about)
        except Exception:
            return None

    return call


def register(ctx):
    leads = {}  # a subagent's session: the one it works for
    began = set()

    def ask(ctx_method, otherwise):
        method = getattr(ctx, ctx_method, None)
        return method() if method else otherwise()

    def step(session, event, **more):
        # (a copy of the session that Hermes runs for itself, beside the turn)
        if not session or ask("fork_origin", str):
            return "", None
        lead = session
        for _ in range(8):
            lead = leads.get(lead, lead)
        payload = {"session_id": lead, "cwd": ask("session_cwd", os.getcwd), "hook_event_name": event, **more}
        if lead != session:
            payload["agent_id"] = session
        return tell(payload)

    @safely
    def pre_llm_call(session_id="", user_message="", **_):
        if isinstance(user_message, list):
            user_message = "\n".join(p.get("text", "") for p in user_message if isinstance(p, dict) and p.get("type") == "text")
        first = session_id not in began
        if session_id in leads:
            events = ["SubagentStart" if first else "Notify"]
        else:
            events = ["SessionStart", "UserPromptSubmit"] if first else ["UserPromptSubmit"]
        began.add(session_id)
        news = [step(session_id, e, **({"prompt": user_message} if e == "UserPromptSubmit" else {}))[0] for e in events]
        news = "\n".join(n for n in news if n)
        return {"context": news} if news else None

    @safely
    def pre_tool_call(tool_name="", args=None, session_id="", tool_call_id=None, **_):
        _, refused = step(session_id, "PreToolUse", tool_name=tool_name, tool_input=args, tool_use_id=tool_call_id, hold_news=True)
        return {"action": "block", "message": refused} if refused else None

    @safely
    def transform_tool_result(tool_name="", args=None, result="", session_id="", tool_call_id=None, **_):
        if not isinstance(result, str):
            return None
        try:
            fields = json.loads(result)
        except ValueError:
            fields = None
        about = {"tool_name": tool_name, "tool_input": args, "tool_use_id": tool_call_id}
        if isinstance(fields, dict):
            said = {k: fields.get(k) for k in ("output", "exit_code", "error", "success")}
            response = {k: v[-60000:] if isinstance(v, str) else v for k, v in said.items() if v not in (None, "")}
        else:
            response = {"output": result[-60000:]}
        news, _ = step(session_id, "PostToolUse", tool_response=response, **about)
        if not news:
            return None
        # (Hermes reads some results itself: what was JSON stays JSON)
        if isinstance(fields, dict):
            return json.dumps({**fields, "news_from_state": news}, ensure_ascii=False)
        return f"{result}\n\n{news}"

    @safely
    def on_session_end(session_id="", **_):
        if session_id in began and session_id not in leads:
            step(session_id, "Stop")

    @safely
    def on_session_finalize(session_id="", old_session_id="", **_):
        over = old_session_id or session_id
        if over in began:
            step(over, "SessionEnd")
            began.discard(over)

    @safely
    def subagent_start(parent_session_id="", child_session_id="", **_):
        if parent_session_id and child_session_id and parent_session_id != child_session_id:
            leads[child_session_id] = parent_session_id

    @safely
    def subagent_stop(child_session_id="", **_):
        if child_session_id in leads:
            step(child_session_id, "SubagentStop")
            began.discard(child_session_id)
            del leads[child_session_id]

    for hook in (pre_llm_call, pre_tool_call, transform_tool_result, on_session_end, on_session_finalize, subagent_start, subagent_stop):
        ctx.register_hook(hook.__name__, hook)
