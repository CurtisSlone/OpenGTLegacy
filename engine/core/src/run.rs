//! The schedule runner: walks a schedule's steps in order, asks the game whether each step's gates are
//! open, and runs it. Generic: the game supplies the step type and what running a step means


use super::schedule::Schedule;

/// The game's side of a schedule run.
pub trait StepRunner<S> {
    /// Whether the step runs now (its gates, evaluated against the world).
    fn gates_open(&mut self, step: &S) -> bool;
    /// Run the step.
    fn run(&mut self, step: &S);
}

/// Run every step of `schedule` whose gates are open, in the schedule's order. Returns how many ran.
pub fn run<S: 'static>(schedule: &Schedule<S>, runner: &mut impl StepRunner<S>) -> usize {
    let mut ran = 0;
    for step in schedule.steps {
        if runner.gates_open(step) {
            runner.run(step);
            ran += 1;
        }
    }
    ran
}

#[cfg(test)]
mod tests;
