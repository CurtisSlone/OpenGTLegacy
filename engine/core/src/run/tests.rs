use super::*;

#[derive(PartialEq, Debug)]
struct Step(&'static str, bool);
static STEPS: &[Step] = &[Step("a", true), Step("b", false), Step("c", true)];

struct Log(Vec<&'static str>);
impl StepRunner<Step> for Log {
    fn gates_open(&mut self, s: &Step) -> bool {
        s.1
    }
    fn run(&mut self, s: &Step) {
        self.0.push(s.0);
    }
}

#[test]
fn runs_open_steps_in_order() {
    let mut l = Log(vec![]);
    assert_eq!(run(&Schedule::new("t", STEPS), &mut l), 2);
    assert_eq!(l.0, ["a", "c"]);
}
