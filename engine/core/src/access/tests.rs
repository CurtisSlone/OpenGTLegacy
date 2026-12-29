use super::{AccessError as E, Plan, Step, When as W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum D {
    Pose,
    Order,
    Size,
    View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum S {
    Motion,
    Race,
    Setup,
    Look,
}

const fn step(name: &'static str, system: S, writes: &'static [D], reads: &'static [(D, W)]) -> Step<D, S> {
    Step {
        name,
        system,
        writes,
        reads,
    }
}

const START: &[Step<D, S>] = &[
    step("size", S::Setup, &[D::Size], &[]),
    step("place", S::Motion, &[D::Pose], &[(D::Size, W::Start)]),
];

#[test]
fn a_plan_that_holds() {
    static TICK: &[Step<D, S>] = &[
        step("look back", S::Look, &[], &[(D::View, W::PrevTick)]),
        step(
            "move",
            S::Motion,
            &[D::Pose],
            &[(D::Size, W::Start), (D::Pose, W::PrevTick)],
        ),
        step("rank", S::Race, &[D::Order], &[(D::Pose, W::ThisTick)]),
        step(
            "look",
            S::Look,
            &[D::View],
            &[(D::Pose, W::ThisTick), (D::Order, W::ThisTick), (D::Size, W::Start)],
        ),
    ];
    let plan = Plan {
        start: START,
        tick: TICK,
    };
    assert_eq!(plan.errors(), vec![]);
    assert!(plan.check().is_ok());
    assert_eq!(
        (plan.writer(D::Pose), plan.writer(D::View)),
        (Some(S::Motion), Some(S::Look))
    );
}

#[test]
fn each_broken_rule_is_named() {
    static TICK: &[Step<D, S>] = &[
        // reads this tick's order before the race writes it
        step("look early", S::Look, &[], &[(D::Order, W::ThisTick)]),
        step("rank", S::Race, &[D::Order], &[]),
        // a second system writing the pose
        step("push", S::Race, &[D::Pose], &[]),
        // last tick's order, after "rank" wrote this tick's
        step("lag", S::Look, &[], &[(D::Order, W::PrevTick)]),
        // the size as a constant is fine, the order is not one
        step("fixed", S::Look, &[], &[(D::Size, W::Start), (D::Order, W::Start)]),
    ];
    static START_BAD: &[Step<D, S>] = &[
        // reads the size before the step that writes it, and the view nobody writes
        step(
            "early",
            S::Motion,
            &[D::Pose],
            &[(D::Size, W::Start), (D::View, W::Start)],
        ),
        step("size", S::Setup, &[D::Size], &[]),
    ];
    let e = Plan {
        start: START_BAD,
        tick: TICK,
    }
    .errors();
    let want = [
        E::TwoWriters {
            datum: D::Pose,
            first: S::Motion,
            second: S::Race,
        },
        E::ReadBeforeWrite {
            datum: D::Size,
            step: "early",
        },
        E::NoWriter {
            datum: D::View,
            step: "early",
        },
        E::ReadBeforeWrite {
            datum: D::Order,
            step: "look early",
        },
        E::PrevTickOverwritten {
            datum: D::Order,
            step: "lag",
            writer: "rank",
        },
        E::NotConstant {
            datum: D::Order,
            step: "fixed",
        },
    ];
    assert_eq!(e, want);
    assert_eq!(
        Plan {
            start: START_BAD,
            tick: TICK
        }
        .check()
        .err()
        .map(|e| e.len()),
        Some(want.len())
    );
}

#[test]
fn one_system_may_write_a_datum_in_several_steps() {
    static TICK: &[Step<D, S>] = &[
        step("move", S::Motion, &[D::Pose], &[]),
        step("settle", S::Motion, &[D::Pose], &[(D::Pose, W::ThisTick)]),
    ];
    assert_eq!(
        Plan {
            start: START,
            tick: TICK
        }
        .errors(),
        vec![]
    );
}
