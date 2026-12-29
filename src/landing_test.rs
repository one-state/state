//! `state land`'s decision and a hook's answer when State can't give one, checked on State's own
//! code. `verified/guarantees/landing` proves `landing::step`, `judged` and `counts`, and
//! `verified/guarantees/fallback` proves `fallback::answer`; these tests tie the proofs to the code
//! State runs, and hold the decision to the one it replaced.

use crate::access_test::{body, item};
use crate::landing::{counts, judged, step, Because, Step, Why};

const RATTLE: &str = include_str!("../verified/guarantees/landing/src/lib.rt");
const RUST: &str = include_str!("landing.rs");
const RATTLE_FALLBACK: &str = include_str!("../verified/guarantees/fallback/src/lib.rt");
const RUST_FALLBACK: &str = include_str!("fallback.rs");
const LAND: &str = include_str!("land.rs");

#[test]
fn rattle_copy_is_verbatim_for_landing_and_the_fallback() {
    for name in ["counts", "step", "judged"] {
        assert_eq!(body(RUST, name, false), body(RATTLE, name, true), "`{name}` differs from State's");
    }
    for e in ["pub enum Why", "pub enum Because", "pub enum Step"] {
        assert_eq!(item(RUST, e), item(RATTLE, e), "`{e}` differs");
    }
    assert_eq!(RUST.matches("pub fn ").count(), 3);
    assert_eq!(RATTLE.matches("pub fn ").count(), 3);
    assert_eq!(body(RUST_FALLBACK, "answer", false), body(RATTLE_FALLBACK, "answer", true), "`answer` differs from State's");
    // the tiny `state-hook` binary answers with the same function
    assert!(include_str!("bin/state-hook.rs").contains("#[path = \"../fallback.rs\"]\nmod fallback;"));
}

/// `state land` moves a branch on `Need::Nothing` only, and makes one only where `step` or `judged`
/// said `Land`; and a pass counts only by `counts`.
#[test]
fn land_moves_only_where_the_proved_step_says_so() {
    let lines: Vec<&str> = LAND.lines().filter(|l| l.contains("Need::Nothing(")).collect();
    assert_eq!(lines.len(), 4, "{lines:#?}");
    assert!(lines[0].trim_start().starts_with("Need::Nothing(why) => match self.moves("), "{}", lines[0]);
    for l in &lines[1..] {
        assert!(l.trim_start().starts_with("Step::Land(Because::"), "{l}");
    }
    assert_eq!(LAND.matches("judged(verdict == Verdict::Clear)").count(), 1);
    assert_eq!(LAND.matches("Need::Check(").count() + LAND.matches("Need::Nothing(").count(), 10);
    assert!(LAND.contains(".filter(|p| counts(known, speaks(p), owed.is_some(), owed.unwrap_or(0), p.ts))"));
    assert!(LAND.contains("step(owed.is_some(), pass.is_some(), known, from.is_some(), from.as_deref() != Some(tip), self.ran, self.light)"));
}

/// What `Landing::need` decided before the eleventh round, from the same facts: which of its eight
/// answers it gave.
fn old(owes: bool, pass: bool, known: bool, base: bool, landed: bool, ran: bool, light: bool, clear: bool) -> &'static str {
    if owes && !pass {
        return "owed";
    }
    if !pass && known {
        return "unseen";
    }
    if !base {
        return "no base";
    }
    if !landed && ran {
        return "ran";
    }
    if !landed {
        return "quiet";
    }
    if !light || !pass {
        return "landed";
    }
    if clear { "clear" } else { "meets" }
}

fn new(owes: bool, pass: bool, known: bool, base: bool, landed: bool, ran: bool, light: bool, clear: bool) -> &'static str {
    let next = match step(owes, pass, known, base, landed, ran, light) {
        Step::Judge => judged(clear),
        next => next,
    };
    match next {
        Step::Check(Why::Owed) => "owed",
        Step::Check(Why::Unseen) => "unseen",
        Step::Check(Why::NoBase) => "no base",
        Step::Land(Because::Ran) => "ran",
        Step::Land(Because::Quiet) => "quiet",
        Step::Check(Why::Landed) => "landed",
        Step::Land(Because::Clear) => "clear",
        Step::Check(Why::Meets) => "meets",
        Step::Judge => "judge",
    }
}

/// The proved decision gives what the old one gave, on every one of the 256 combinations of facts.
#[test]
fn the_decision_is_the_one_it_replaced() {
    for n in 0..256u32 {
        let b = |i: u32| n >> i & 1 == 1;
        let facts = (b(0), b(1), b(2), b(3), b(4), b(5), b(6), b(7));
        assert_eq!(new(b(0), b(1), b(2), b(3), b(4), b(5), b(6), b(7)), old(b(0), b(1), b(2), b(3), b(4), b(5), b(6), b(7)), "{facts:?}");
    }
    // a pass counts after the debt only, and for the check that is known
    for (known, speaks, owes, since, ts, counted) in [(false, false, false, 0, 0, true), (true, false, false, 0, 0, false), (true, true, true, 5, 5, false), (true, true, true, 5, 6, true), (false, false, true, 9, 1, false)] {
        assert_eq!(counts(known, speaks, owes, since, ts), counted, "{known} {speaks} {owes} {since} {ts}");
    }
}

/// When State can't answer, no agent is stopped: whatever the kind and the event, the answer is
/// none, `{}` or an explicit allow or continue, read from any payload.
#[test]
fn a_hook_state_cannot_answer_lets_the_agent_go_on() {
    let allows = ["", "{}", r#"{"decision":"allow"}"#, r#"{"permission":"allow"}"#, r#"{"continue":true}"#, r#"{"continue":true,"permission":"allow"}"#];
    let kinds = ["claude", "codex", "antigravity", "grok", "cursor", "gemini", "copilot", "opencode", "pi", "hermes", "", "Grok"];
    let events = ["PreToolUse", "preToolUse", "beforeShellExecution", "beforeMCPExecution", "beforeReadFile", "beforeSubmitPrompt", "afterFileEdit", "Stop", "", "pretooluse"];
    for k in kinds {
        for e in events {
            let a = crate::fallback::answer(k, e);
            assert!(allows.contains(&a), "{k} {e}: {a}");
            for payload in [format!(r#"{{"hook_event_name": "{e}"}}"#), format!(r#"{{"hookEventName":"{e}","x":1}}"#), "not json".to_string(), String::new()] {
                assert!(allows.contains(&crate::fallback::answer_to(k, payload.as_bytes())), "{k} {payload}");
            }
        }
    }
}
