//! Who writes and who reads each datum of a shared world, checked when a plan is built.
//!
//! A [`Plan`] is two ordered lists of [`Step`]s: the steps that run once at the start (a race's set-up) and the
//! steps of one tick. Each step names the system that runs it, the data it writes and the data it reads, each read
//! with [`When`] the value it wants was written. [`Plan::check`] holds a plan to these rules:
//!
//! * **One writer.** Every datum is written by exactly one system. The same system may write it in several steps
//!   (at the start and every tick).
//! * **Every read has a writer.** A datum read is written somewhere in the plan.
//! * **Reads match the order.** In the tick, a [`When::ThisTick`] read comes after a tick step that writes the
//!   datum; a [`When::PrevTick`] read comes at or before every tick step that writes it, so it sees last tick's
//!   value; a [`When::Start`] read is of a datum written by a start step and never by a tick step. A start step
//!   reads only what an earlier start step wrote (its `When` says nothing more there).
//!
//! The check gives every broken rule at once, as values, so a plan that does not hold is an error the game can
//! report at start, not a panic.

use std::fmt::Debug;

/// When the value a step reads was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    /// Earlier in this tick.
    ThisTick,
    /// In the last tick: every tick writer of the datum runs at or after the reader.
    PrevTick,
    /// At the start, and not changed by the tick.
    Start,
}

/// One step of a plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step<D: 'static, S> {
    pub name: &'static str,
    pub system: S,
    pub writes: &'static [D],
    pub reads: &'static [(D, When)],
}

/// The start steps and the tick steps, each list in the order they run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan<D: 'static, S: 'static> {
    pub start: &'static [Step<D, S>],
    pub tick: &'static [Step<D, S>],
}

/// One broken rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessError<D, S> {
    /// Two systems write the same datum.
    TwoWriters { datum: D, first: S, second: S },
    /// A step reads a datum that no step writes.
    NoWriter { datum: D, step: &'static str },
    /// A this-tick read with no tick writer before it.
    ReadBeforeWrite { datum: D, step: &'static str },
    /// A last-tick read that a tick writer before it would overwrite first.
    PrevTickOverwritten {
        datum: D,
        step: &'static str,
        writer: &'static str,
    },
    /// A start read of a datum that the tick writes, or that no start step writes.
    NotConstant { datum: D, step: &'static str },
}

impl<D: Copy + PartialEq + Debug, S: Copy + PartialEq + Debug> Plan<D, S> {
    /// Every rule the plan breaks; empty when it holds.
    pub fn errors(&self) -> Vec<AccessError<D, S>> {
        let mut errors = Vec::new();
        let mut owners: Vec<(D, S)> = Vec::new();
        for step in self.start.iter().chain(self.tick) {
            for &d in step.writes {
                match owners.iter().find(|(o, _)| *o == d) {
                    Some(&(_, first)) if first != step.system => {
                        let e = AccessError::TwoWriters {
                            datum: d,
                            first,
                            second: step.system,
                        };
                        if !errors.contains(&e) {
                            errors.push(e);
                        }
                    }
                    Some(_) => {}
                    None => owners.push((d, step.system)),
                }
            }
        }
        let written = |steps: &[Step<D, S>], d: D| steps.iter().any(|s| s.writes.contains(&d));
        let owned = |d: D| owners.iter().any(|(o, _)| *o == d);
        for (i, step) in self.start.iter().enumerate() {
            for &(d, _) in step.reads {
                if !owned(d) {
                    errors.push(AccessError::NoWriter {
                        datum: d,
                        step: step.name,
                    });
                } else if !written(&self.start[..i], d) {
                    errors.push(AccessError::ReadBeforeWrite {
                        datum: d,
                        step: step.name,
                    });
                }
            }
        }
        for (i, step) in self.tick.iter().enumerate() {
            for &(d, when) in step.reads {
                if !owned(d) {
                    errors.push(AccessError::NoWriter {
                        datum: d,
                        step: step.name,
                    });
                    continue;
                }
                match when {
                    When::Start => {
                        if written(self.tick, d) || !written(self.start, d) {
                            errors.push(AccessError::NotConstant {
                                datum: d,
                                step: step.name,
                            });
                        }
                    }
                    When::ThisTick => {
                        if !written(&self.tick[..i], d) {
                            errors.push(AccessError::ReadBeforeWrite {
                                datum: d,
                                step: step.name,
                            });
                        }
                    }
                    When::PrevTick => {
                        if let Some(w) = self.tick[..i].iter().find(|s| s.writes.contains(&d)) {
                            errors.push(AccessError::PrevTickOverwritten {
                                datum: d,
                                step: step.name,
                                writer: w.name,
                            });
                        }
                    }
                }
            }
        }
        errors
    }

    /// The plan, when it holds; else every rule it breaks.
    pub fn check(self) -> Result<Self, Vec<AccessError<D, S>>> {
        let errors = self.errors();
        if errors.is_empty() { Ok(self) } else { Err(errors) }
    }

    /// The system that writes `datum`, if any step does.
    pub fn writer(&self, datum: D) -> Option<S> {
        self.start
            .iter()
            .chain(self.tick)
            .find(|s| s.writes.contains(&datum))
            .map(|s| s.system)
    }
}

#[cfg(test)]
mod tests;
