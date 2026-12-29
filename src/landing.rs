//! `state land`: when a branch lands without its check running (again). `Landing::need` gathers what
//! is known of the branch (with git), and these decide. `verified/guarantees/landing` proves them in
//! Rattle: a branch lands without its check only where a pass that counts speaks for its work (or no
//! check is known and it owes none), and nothing landed since or what landed was judged to alter
//! nothing it changed or uses; and where that holds, the check does not run in vain.
//! `src/landing_test.rs` checks that these are the proved ones, character for character.

/// Why the check has to run before the branch lands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// the branch owes a pass (its check failed here, or a conflict was solved by hand), and no pass
    /// since speaks for its work
    Owed,
    /// a check is known, and no pass of it speaks for the branch's work
    Unseen,
    /// what the target and the branch have in common cannot be told
    NoBase,
    /// something landed, and there is no pass to hold it against, or that is turned off
    Landed,
    /// what landed meets what the branch changed or uses, or State cannot tell
    Meets,
}

/// Why the branch lands without the check running (again).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Because {
    /// the check passed on the merged state, in this call
    Ran,
    /// nothing landed since the pass, or since the branch began where no check is known
    Quiet,
    /// what landed since the pass alters nothing the branch changed or uses
    Clear,
}

/// What comes next for a branch on its way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Check(Why),
    Land(Because),
    /// hold what landed against what the branch has (`light/judge.rs`), and ask `judged`
    Judge,
}

/// Whether a pass of a check counts for the branch: where a check is known, it speaks for that one
/// (`speaks`), and where the branch owes a pass since `since`, it came after.
pub fn counts(known: bool, speaks: bool, owes: bool, since: i64, ts: i64) -> bool {
    (!known || speaks) && (!owes || ts > since)
}

/// The next step, from what is known of the branch: whether it owes a pass, whether a pass that
/// counts speaks for its work (`pass`), whether a check is known, whether the commit it has in
/// common with the target is known (`base`) and, if so, whether anything landed since the pass or
/// the branch's beginning, whether the check ran in this call, and whether judging by names is on.
pub fn step(owes: bool, pass: bool, known: bool, base: bool, landed: bool, ran: bool, light: bool) -> Step {
    if owes && !pass {
        return Step::Check(Why::Owed);
    }
    if !pass && known {
        return Step::Check(Why::Unseen);
    }
    if !base {
        return Step::Check(Why::NoBase);
    }
    if !landed && ran {
        return Step::Land(Because::Ran);
    }
    if !landed {
        return Step::Land(Because::Quiet);
    }
    if !light || !pass {
        return Step::Check(Why::Landed);
    }
    Step::Judge
}

/// The step after judging: `clear` when what landed alters nothing the branch changed or uses.
pub fn judged(clear: bool) -> Step {
    if clear {
        return Step::Land(Because::Clear);
    }
    Step::Check(Why::Meets)
}
