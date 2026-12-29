use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use Backend::{Dx12, Gl, Vulkan};

const ORDER: [Backend; 3] = [Dx12, Vulkan, Gl];

/// What an API of the fake machine does.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Works,
    /// Only a software adapter.
    Software,
    /// An error that comes back.
    Fails,
    CrashesListing,
    CrashesAtDevice,
    CrashesBeforePicture,
}
use Does::*;

/// A folder of its own for each test, and its machine.
struct Machine {
    dir: PathBuf,
    cards: &'static str,
    does: [Does; 3],
    chosen: Backend,
}

/// How a start went: the API on the screen, or where the program died.
#[derive(Debug, PartialEq)]
enum Went {
    Shown(Backend),
    Died(Backend),
    Nothing,
}

impl Machine {
    fn new(name: &str, does: [Does; 3]) -> Machine {
        let dir = std::env::temp_dir().join(format!("gtl-graphics-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Machine { dir, cards: "a card 1.0", does, chosen: Backend::Auto }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    fn tries(&self) -> Tries {
        Tries::new(self.file(), self.cards.into(), &ORDER, self.chosen, |_| {})
    }

    fn open(&self, t: &mut Tries, at: &std::cell::Cell<Backend>) -> Result<Backend, String> {
        t.open(&AdapterChoice::Auto, |b, a, stage| {
            at.set(b);
            let does = self.does[ORDER.iter().position(|x| *x == b).unwrap()];
            assert!(does != CrashesListing, "the driver crashed");
            match (does, a) {
                (Fails, _) => return Err("no device".into()),
                (Software, AdapterChoice::Hardware) => return Err("no adapter listed".into()),
                _ => {}
            }
            stage(OpenStage::Device);
            assert!(does != CrashesAtDevice, "the driver crashed");
            Ok(b)
        })
    }

    /// A whole start. A crash is a panic: nothing after it runs, and nothing is put back.
    fn start(&self) -> (Went, Option<String>) {
        let at = std::cell::Cell::new(Backend::Auto);
        let told = std::cell::RefCell::new(None);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let mut t = self.tries();
            told.replace(t.told.clone());
            let b = self.open(&mut t, &at).ok()?;
            assert!(self.does[ORDER.iter().position(|x| *x == b).unwrap()] != CrashesBeforePicture, "the driver crashed");
            while !t.pictured() {}
            Some(b)
        }));
        let went = match r {
            Ok(Some(b)) => Went::Shown(b),
            Ok(None) => Went::Nothing,
            Err(_) => Went::Died(at.get()),
        };
        (went, told.into_inner())
    }

    fn went(&self) -> Went {
        self.start().0
    }

    fn line(&self, b: Backend) -> Line {
        Note::read(&self.file()).of(b)
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn one_that_works_is_used_and_noted() {
    let m = Machine::new("works", [Works; 3]);
    assert_eq!(m.start(), (Went::Shown(Dx12), None));
    assert_eq!(m.line(Dx12), Line { good: true, points: 0, trying: None });
    assert_eq!(m.went(), Went::Shown(Dx12));
}

/// The player's case: the adapters' list ends the game. One crash, and the next start goes on to the next API, for good.
#[test]
fn a_crash_while_listing_or_opening_is_left_out_at_once() {
    for (name, does) in [("listing", CrashesListing), ("device", CrashesAtDevice)] {
        let m = Machine::new(name, [does, Works, Works]);
        assert_eq!(m.went(), Went::Died(Dx12));
        let (went, told) = m.start();
        assert_eq!(went, Went::Shown(Vulkan));
        assert!(told.unwrap().starts_with("DirectX 12 stopped the game"));
        // (told once)
        assert_eq!(m.start(), (Went::Shown(Vulkan), None));
    }
}

#[test]
fn a_crash_before_the_first_picture_takes_two_in_a_row() {
    let m = Machine::new("picture", [CrashesBeforePicture, Works, Works]);
    assert_eq!(m.went(), Went::Died(Dx12));
    assert_eq!(m.went(), Went::Died(Dx12));
    assert_eq!(m.went(), Went::Shown(Vulkan));
}

#[test]
fn what_worked_here_gets_a_second_chance() {
    let mut m = Machine::new("second", [Works; 3]);
    assert_eq!(m.went(), Went::Shown(Dx12));
    m.does[0] = CrashesListing;
    assert_eq!(m.went(), Went::Died(Dx12));
    m.does[0] = Works;
    assert_eq!(m.went(), Went::Shown(Dx12));
    assert_eq!(m.line(Dx12).points, 0, "a picture takes the points away");
    m.does[0] = CrashesListing;
    assert_eq!((m.went(), m.went()), (Went::Died(Dx12), Went::Died(Dx12)));
    assert_eq!(m.went(), Went::Shown(Vulkan));
}

#[test]
fn two_bad_drivers_leave_the_third() {
    let m = Machine::new("two", [CrashesListing, CrashesAtDevice, Works]);
    assert_eq!((m.went(), m.went()), (Went::Died(Dx12), Went::Died(Vulkan)));
    assert_eq!((m.went(), m.went()), (Went::Shown(Gl), Went::Shown(Gl)));
}

#[test]
fn with_all_left_out_all_are_tried_again() {
    let mut m = Machine::new("all", [CrashesListing; 3]);
    assert_eq!((m.went(), m.went(), m.went()), (Went::Died(Dx12), Went::Died(Vulkan), Went::Died(Gl)));
    let (went, told) = m.start();
    assert_eq!(went, Went::Died(Dx12));
    assert!(told.unwrap().contains("all were tried again"));
    // and round again, until one works
    m.does[1] = Works;
    assert_eq!(m.went(), Went::Shown(Vulkan));
}

/// An error that comes back goes on to the next API in the same start, and is no crash.
#[test]
fn an_error_goes_on_at_once_and_is_not_held_against_it() {
    let mut m = Machine::new("error", [Fails, Fails, Works]);
    assert_eq!(m.went(), Went::Shown(Gl));
    assert_eq!((m.line(Dx12), m.line(Vulkan)), (Line::default(), Line::default()));
    m.does = [Fails; 3];
    assert_eq!(m.went(), Went::Nothing);
    m.does[0] = Works;
    assert_eq!(m.went(), Went::Shown(Dx12));
}

/// A graphics card on a later API comes before the software renderer of an earlier one; with none, the software.
#[test]
fn hardware_on_any_api_comes_before_software() {
    let mut m = Machine::new("software", [Software, Fails, Works]);
    assert_eq!(m.went(), Went::Shown(Gl));
    m.does[2] = Fails;
    assert_eq!(m.went(), Went::Shown(Dx12));
}

/// Closed before the first picture, or ended by an error of the game's own: nothing is counted, however often.
#[test]
fn an_orderly_end_before_the_first_picture_is_no_crash() {
    let m = Machine::new("closed", [Works; 3]);
    for _ in 0..4 {
        let mut t = m.tries();
        assert_eq!(m.open(&mut t, &Backend::Auto.into()), Ok(Dx12));
        assert_eq!(m.line(Dx12).trying, Some(Stage::Picture));
        assert!(!t.pictured());
        drop(t);
        assert_eq!(m.line(Dx12), Line::default());
    }
    // killed from outside there (nothing runs): one point, and the next picture takes it away
    let mut t = m.tries();
    m.open(&mut t, &Backend::Auto.into()).unwrap();
    std::mem::forget(t);
    assert_eq!(m.went(), Went::Shown(Dx12));
    assert_eq!(m.line(Dx12), Line { good: true, points: 0, trying: None });
    // the device lost while the first picture was drawn: that counts
    let mut t = m.tries();
    m.open(&mut t, &Backend::Auto.into()).unwrap();
    t.failed();
    drop(t);
    assert_eq!(m.line(Dx12).trying, Some(Stage::Picture));
}

#[test]
fn the_players_choice_is_always_tried() {
    let mut m = Machine::new("chosen", [CrashesListing, Works, Works]);
    m.chosen = Dx12;
    for _ in 0..4 {
        assert_eq!(m.went(), Went::Died(Dx12));
    }
    // one that only fails: the others after it
    m.does[0] = Fails;
    assert_eq!(m.went(), Went::Shown(Vulkan));
    m.chosen = Gl;
    assert_eq!(m.went(), Went::Shown(Gl));
    m.chosen = Backend::Auto;
    assert_eq!(m.went(), Went::Shown(Vulkan), "DirectX 12 is still left out");
}

#[test]
fn another_driver_or_the_options_row_forgets_the_note() {
    let mut m = Machine::new("forget", [CrashesListing, Works, Works]);
    assert_eq!((m.went(), m.went()), (Went::Died(Dx12), Went::Shown(Vulkan)));
    m.does[0] = Works;
    assert_eq!(m.went(), Went::Shown(Vulkan));
    m.cards = "a card 1.1";
    assert_eq!(m.went(), Went::Shown(Dx12));
    m.does[0] = CrashesListing;
    // (cards that cannot be read leave the note as it is)
    m.cards = "";
    assert_eq!((m.went(), m.went(), m.went()), (Went::Died(Dx12), Went::Died(Dx12), Went::Shown(Vulkan)));
    m.does[0] = Works;
    forget(&m.file()).unwrap();
    forget(&m.file()).unwrap();
    assert_eq!(m.went(), Went::Shown(Dx12));
}

/// A second start while the first is still opening does not undo what the first finds out.
#[test]
fn two_starts_at_once_each_write_their_own_line() {
    let m = Machine::new("twice", [Works; 3]);
    let mut first = m.tries();
    m.open(&mut first, &Backend::Auto.into()).unwrap();
    let mut second = m.tries();
    m.open(&mut second, &Backend::Auto.into()).unwrap();
    while !second.pictured() {}
    while !first.pictured() {}
    drop((first, second));
    assert_eq!(m.went(), Went::Shown(Dx12));
}

#[test]
fn a_note_that_does_not_read_is_no_note() {
    let m = Machine::new("torn", [Works; 3]);
    for t in ["", "\0\0\0", "dx12 = good\nvulkan = new x trying listing\ngl = new 9 trying flying\ncards", "dx12 =\n"] {
        std::fs::write(m.file(), t).unwrap();
        assert_eq!(m.went(), Went::Shown(Dx12), "{t:?}");
    }
    // a folder that cannot be written: the game starts all the same
    let t = Tries::new(m.dir.join("no/such").join(FILE), String::new(), &ORDER, Backend::Auto, |_| {});
    assert_eq!(t.go, ORDER);
    let l = Line { good: true, points: 1, trying: Some(Stage::Device) };
    assert_eq!(Line::parse(&l.text()), Some(l));
}
