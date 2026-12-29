//! XInput's controllers and Sony's own in the same four slots, each controller once.
//!
//! Steam Input and DS4Windows show a DualSense to games as an XInput controller, often beside the DualSense itself. Read
//! both and each press counts twice. Nothing says which belongs together, so the presses say it ([`Places`]):
//!
//! * While there are only controllers of one kind, each has a slot at once.
//! * With both kinds, the one that came later waits for its first press. If one of the other kind is pressed within
//!   [`TOGETHER`], the two are the same: the XInput one has the slot (its program also does the vibration) and Sony's is not
//!   read. If not, both have a slot.
//! * Three presses on one of a pair that the other does not have, and they are two after all.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::PadSnapshot;
use crate::feed::{EMPTY_EVERY, PadSource};
use crate::playstation::pads::{Log, PlayStation};
use crate::rumble::Motors;

/// Two presses this close are one.
const TOGETHER: Duration = Duration::from_millis(100);
/// This many presses on one alone make two of a pair.
const ALONE: u8 = 3;

/// A controller: XInput's number, or Sony's ([`PlayStation::states`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    XInput(usize),
    Sony(u32),
}

#[derive(Clone, Debug)]
struct One {
    who: Who,
    /// The buttons down, a bit each.
    down: u16,
    /// When it came: in which step.
    came: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Open,
    Same,
    Two,
}

/// One of each kind.
#[derive(Clone, Debug)]
struct Pair {
    x: Who,
    sony: Who,
    is: Verdict,
    /// A press on one that the other has not had yet.
    waits: Option<(Who, Instant)>,
    alone: u8,
}

/// Which controller is in which slot.
#[derive(Debug, Default)]
struct Places {
    all: Vec<One>,
    pairs: Vec<Pair>,
    slots: [Option<Who>; 4],
    step: u64,
}

/// The buttons (a trigger and a stick do not start at the same moment in both, so they do not count).
fn buttons(p: &PadSnapshot) -> u16 {
    [p.up, p.down, p.left, p.right, p.a, p.b, p.x, p.y, p.lb, p.rb, p.start, p.back, p.l3, p.r3]
        .iter()
        .enumerate()
        .fold(0, |n, (i, on)| n | u16::from(*on) << i)
}

impl Places {
    /// What is there at `now`; the slots after it. `say` gets what was found out, for the log.
    fn step(&mut self, there: &[(Who, PadSnapshot)], now: Instant, say: &mut dyn FnMut(String)) -> [Option<Who>; 4] {
        self.step += 1;
        // gone
        let is = |w: &Who| there.iter().any(|t| t.0 == *w);
        self.all.retain(|o| is(&o.who));
        self.pairs.retain(|p| is(&p.x) && is(&p.sony));
        // presses, and those that are new (what they hold already is no press)
        for (who, s) in there {
            let down = buttons(s);
            if let Some(o) = self.all.iter_mut().find(|o| o.who == *who) {
                if down & !o.down != 0 {
                    self.pairs.iter_mut().filter(|p| p.x == *who || p.sony == *who).for_each(|p| p.press(*who, now, say));
                }
                o.down = down;
                continue;
            }
            for o in &self.all {
                let (x, sony) = match (*who, o.who) {
                    (x @ Who::XInput(_), y @ Who::Sony(_)) | (y @ Who::Sony(_), x @ Who::XInput(_)) => (x, y),
                    _ => continue,
                };
                self.pairs.push(Pair { x, sony, is: Verdict::Open, waits: None, alone: 0 });
            }
            self.all.push(One { who: *who, down, came: self.step });
        }
        self.pairs.iter_mut().for_each(|p| p.late(now, say));
        // (who has found its own is nobody else's)
        for k in 0..self.pairs.len() {
            let one = self.pairs[k].clone();
            let other = |p: &&mut Pair| p.is == Verdict::Open && (p.x == one.x || p.sony == one.sony);
            if one.is == Verdict::Same {
                self.pairs.iter_mut().filter(other).for_each(|p| p.is = Verdict::Two);
            }
        }
        self.place()
    }

    fn place(&mut self) -> [Option<Who>; 4] {
        let came = |w: Who| self.all.iter().find(|o| o.who == w).map_or(0, |o| o.came);
        let shown = |w: Who| {
            self.all.iter().any(|o| o.who == w)
                && self.pairs.iter().all(|p| match p.is {
                    Verdict::Two => true,
                    Verdict::Same => p.sony != w,
                    // (both at once: Sony's waits)
                    Verdict::Open => w != if came(p.x) > came(p.sony) { p.x } else { p.sony },
                })
        };
        let shown: Vec<Who> = self.all.iter().map(|o| o.who).filter(|w| shown(*w)).collect();
        // one that turns out to be another hands it its slot, so nobody loses a controller
        for p in self.pairs.iter().filter(|p| p.is == Verdict::Same) {
            let at = self.slots.iter().position(|s| *s == Some(p.sony));
            if let Some(k) = at.filter(|_| shown.contains(&p.x) && !self.slots.contains(&Some(p.x))) {
                self.slots[k] = Some(p.x);
            }
        }
        for s in &mut self.slots {
            *s = s.filter(|w| shown.contains(w));
        }
        for w in shown {
            if self.slots.contains(&Some(w)) {
                continue;
            }
            // (XInput's in its own place when that is free: without any of Sony's, all is as XInput has it)
            let own = match w {
                Who::XInput(i) if self.slots.get(i) == Some(&None) => Some(i),
                _ => self.slots.iter().position(Option::is_none),
            };
            if let Some(k) = own {
                self.slots[k] = Some(w);
            }
        }
        self.slots
    }
}

impl Pair {
    fn press(&mut self, who: Who, now: Instant, say: &mut dyn FnMut(String)) {
        self.late(now, say);
        match self.waits {
            Some((w, _)) if w != who => {
                self.waits = None;
                self.alone = 0;
                if self.is == Verdict::Open {
                    self.is = Verdict::Same;
                    say(format!("controllers: {} and {} are one: read through XInput", name(self.x), name(self.sony)));
                }
            }
            Some(_) => {}
            None => self.waits = Some((who, now)),
        }
    }

    /// The other one's press did not come in time.
    fn late(&mut self, now: Instant, say: &mut dyn FnMut(String)) {
        if self.waits.is_none_or(|(_, t)| now.saturating_duration_since(t) <= TOGETHER) {
            return;
        }
        self.waits = None;
        self.alone = self.alone.saturating_add(1);
        if self.is == Verdict::Open || (self.is == Verdict::Same && self.alone >= ALONE) {
            self.is = Verdict::Two;
            say(format!("controllers: {} and {} are two controllers", name(self.x), name(self.sony)));
        }
    }
}

fn name(w: Who) -> String {
    match w {
        Who::XInput(i) => format!("XInput {}", i + 1),
        Who::Sony(n) => format!("Sony's number {n}"),
    }
}

/// Sony's controllers, for [`Together`].
pub(crate) trait Sony: Send {
    fn states(&self) -> Vec<(u32, PadSnapshot)>;
    fn shake(&self, id: u32, m: Motors);
}

impl Sony for PlayStation {
    fn states(&self) -> Vec<(u32, PadSnapshot)> {
        PlayStation::states(self)
    }

    fn shake(&self, id: u32, m: Motors) {
        PlayStation::shake(self, id, m);
    }
}

/// Both kinds as one source of four slots.
pub(crate) struct Together {
    x: Box<dyn PadSource>,
    sony: Box<dyn Sony>,
    log: Log,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    places: Places,
    slots: [Option<Who>; 4],
    x: [Option<PadSnapshot>; 4],
    /// When each of XInput's empty slots is looked at again.
    next: [Option<Instant>; 4],
    motors: [Motors; 4],
}

impl Together {
    pub(crate) fn new(x: Box<dyn PadSource>, sony: Box<dyn Sony>, log: Log) -> Together {
        Together { x, sony, log, now: Mutex::default() }
    }

    fn tell(&self, who: Who, m: Motors) -> bool {
        match who {
            Who::XInput(i) => self.x.shake(i, m),
            Who::Sony(n) => {
                // (its own thread tells it, and says it again when it was not taken)
                self.sony.shake(n, m);
                true
            }
        }
    }
}

impl PadSource for Together {
    /// XInput's slot `i` is read too, whatever slot it is shown in.
    fn read(&self, i: usize) -> Option<PadSnapshot> {
        let mut n = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        let n = &mut *n;
        let t = Instant::now();
        if n.next.get(i)?.is_none_or(|at| t >= at) {
            n.x[i] = self.x.read(i);
            n.next[i] = n.x[i].is_none().then(|| Instant::now() + EMPTY_EVERY);
        }
        let sony = self.sony.states();
        let x = n.x.iter().enumerate().filter_map(|(k, s)| Some((Who::XInput(k), (*s)?)));
        let there: Vec<(Who, PadSnapshot)> = x.chain(sony.into_iter().map(|(k, s)| (Who::Sony(k), s))).collect();
        let slots = n.places.step(&there, t, &mut |l| (self.log)(&l));
        for ((is, was), m) in slots.into_iter().zip(n.slots).zip(n.motors).filter(|((is, was), _)| is != was) {
            // what is in the slot no more rests; what took its place goes on as the slot was told
            if let Some(was) = was {
                self.tell(was, Motors::OFF);
            }
            if let Some(is) = is.filter(|_| m != Motors::OFF) {
                self.tell(is, m);
            }
        }
        n.slots = slots;
        let who = slots[i]?;
        there.iter().find(|s| s.0 == who).map(|s| s.1)
    }

    /// (Without XInput Sony's are still read.)
    fn error(&self) -> Option<String> {
        None
    }

    fn shake(&self, i: usize, m: Motors) -> bool {
        let mut n = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(who) = n.slots.get(i).copied().flatten() else { return false };
        n.motors[i] = m;
        self.tell(who, m)
    }

    fn shakes(&self, i: usize) -> Option<bool> {
        let who = self.now.lock().unwrap_or_else(PoisonError::into_inner).slots.get(i).copied().flatten()?;
        match who {
            Who::XInput(k) => self.x.shakes(k),
            Who::Sony(_) => Some(true),
        }
    }

    /// (XInput's own empty slots are read no more often than [`EMPTY_EVERY`].)
    fn empty_every(&self) -> Duration {
        Duration::from_millis(4)
    }
}

#[cfg(test)]
mod tests;
