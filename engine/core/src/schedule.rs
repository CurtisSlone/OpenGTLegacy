//! The generic shape of a schedule: an ordered list of steps as data. The profile that fills it defines its own
//! step type (with whatever cadence and iteration words its tick has); [`crate::run`] walks it.

/// A schedule: an ordered list of steps of one kind.
#[derive(Clone, Copy, Debug)]
pub struct Schedule<S: 'static> {
    pub name: &'static str,
    pub steps: &'static [S],
}

impl<S: PartialEq + 'static> Schedule<S> {
    pub const fn new(name: &'static str, steps: &'static [S]) -> Self {
        Schedule { name, steps }
    }
    /// The position of a step in the order (`None`: not in this schedule).
    pub fn position(&self, step: &S) -> Option<usize> {
        self.steps.iter().position(|s| s == step)
    }
}
