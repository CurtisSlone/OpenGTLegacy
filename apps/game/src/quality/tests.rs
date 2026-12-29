use std::time::Duration;

use engine_render::Timed;
use Quality::{High, Low, Medium};

use super::*;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let d = std::env::temp_dir().join(format!("gtl-quality-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Place(d)
    }

    fn auto(&self, card: &str) -> Auto {
        Auto::new(self.0.join(FILE), card, false, |_| {})
    }

    /// A start in `window` where the levels take `t`. Whether it measured.
    fn start(&self, window: Size, t: &[(Quality, f64)]) -> (Auto, bool) {
        let mut a = self.auto("c");
        let size = a.wanted(window);
        if let Some(size) = size {
            a.measure(size, |_| Ok(times(t)));
        }
        (a, size.is_some())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn times(t: &[(Quality, f64)]) -> Measured {
    let times = t.iter().map(|&(level, ms)| Timed { level, ms, first_ms: ms }).collect();
    Measured { times, prepared_ms: 1.0, drawn_ms: 1.0 }
}

const WINDOW: Size = (1600, 900);
const FAST: [(Quality, f64); 3] = [(Low, 1.0), (Medium, 2.0), (High, 3.0)];
const MIDDLE: [(Quality, f64); 3] = [(Low, 4.0), (Medium, 9.0), (High, 14.0)];
const WEAK: [(Quality, f64); 1] = [(Low, 14.0)];

/// A race on Auto with its pictures `gap` ms apart. Auto's level after it.
fn run(a: &mut Auto, gap: f64) -> Quality {
    race(&mut a.watch, 40.0, &[gap], 60.0);
    let drawn = a.level(None);
    a.race_over(None, drawn, WINDOW);
    a.level(None)
}

/// `seconds` of a race with the pictures `gaps` (ms) apart in turn.
fn race(w: &mut Watch, seconds: f64, gaps: &[f64], rate: f64) {
    let (mut now, mut t) = (Instant::now(), 0.0);
    for g in gaps.iter().cycle() {
        if t >= seconds {
            break;
        }
        w.shown(now, true, 0.0, rate);
        now += Duration::from_secs_f64(g / 1e3);
        t += g / 1e3;
    }
}

fn slow(seconds: f64, gaps: &[f64], rate: f64) -> bool {
    let mut w = Watch::default();
    race(&mut w, seconds, gaps, rate);
    w.over().is_some_and(|r| r.was_slow())
}

#[test]
fn the_highest_level_fast_enough_is_taken() {
    assert_eq!(decide(&times(&[(Low, 1.0), (Medium, 2.0), (High, 3.0)])), High);
    assert_eq!(decide(&times(&[(Low, 1.0), (Medium, 2.0), (High, ENOUGH_MS)])), High);
    assert_eq!(decide(&times(&[(Low, 4.0), (Medium, 10.0), (High, 11.1)])), Medium);
    assert_eq!(decide(&times(&[(Low, 4.0), (Medium, 14.0)])), Low);
    // none is fast enough; no time was left for High
    assert_eq!(decide(&times(&[(Low, 40.0)])), Low);
    assert_eq!(decide(&times(&[(Low, 4.0), (Medium, 9.0)])), Medium);
}

#[test]
fn a_fast_machine_is_measured_once_and_again_with_another_card() {
    let p = Place::new("once");
    let mut a = p.auto("Dx12; a card; 1.0");
    assert_eq!((a.wanted(WINDOW), a.level(None)), (Some(WINDOW), Medium));
    a.measure(WINDOW, |size| {
        assert_eq!(size, WINDOW);
        Ok(times(&FAST))
    });
    let a = p.auto("Dx12; a card; 1.0");
    assert_eq!((a.wanted(WINDOW), a.level(None)), (None, High));
    for other in ["Dx12; a card; 1.1", "Vulkan; a card; 1.0", "Dx12; another; 1.0"] {
        assert!(p.auto(other).wanted(WINDOW).is_some(), "{other}");
    }
    forget(&p.0.join(FILE)).unwrap();
    assert!(p.auto("Dx12; a card; 1.0").wanted(WINDOW).is_some());
    // what does not read is no note
    for t in ["", "level = high\n", "card = c\nlevel = best\nconfirmed = yes\nsize = 1 x 1\n", "\0\0"] {
        std::fs::write(p.0.join(FILE), t).unwrap();
        assert!(p.auto("c").wanted(WINDOW).is_some(), "{t:?}");
    }
}

#[test]
fn the_note_reads_back() {
    let n = Note {
        level: Low,
        confirmed: Confirmed::No,
        size: (1600, 900),
        raced: Some((3840, 2160)),
        most: Medium,
        slow: vec![High, Medium],
        why: "a = b".into(),
    };
    assert_eq!(Note::parse(&n.text("c"), "c"), Some(n.clone()));
    assert_eq!(Note::parse(&n.text("c"), "d"), None);
    assert_eq!(Note::parse(&Note::default().text("c"), "c"), Some(Note::default()));
}

#[test]
fn less_than_high_is_measured_once_more_and_the_higher_stays() {
    for (first, second, is) in [(&WEAK[..], &FAST[..], High), (&WEAK, &MIDDLE, Medium), (&MIDDLE, &WEAK, Medium), (&WEAK, &WEAK, Low)] {
        let p = Place::new("twice");
        assert!(p.start(WINDOW, first).1);
        assert!(std::fs::read_to_string(p.0.join(FILE)).unwrap().contains("\nconfirmed = no\n"));
        let (a, measured) = p.start(WINDOW, second);
        assert!(measured);
        assert_eq!(a.level(None), is);
        assert!(std::fs::read_to_string(p.0.join(FILE)).unwrap().contains("\nconfirmed = yes\n"));
        assert!(!p.start(WINDOW, &FAST).1, "no third time");
    }
    // a software adapter is asked once
    let p = Place::new("software");
    let mut a = Auto::new(p.0.join(FILE), "c", true, |_| {});
    a.measure(WINDOW, |_| Ok(times(&WEAK)));
    assert_eq!((a.level(None), a.wanted(WINDOW)), (Low, None));
}

#[test]
fn a_failed_measurement_starts_on_medium() {
    // an error: once more, as any first result under High
    let p = Place::new("failed");
    for again in [true, false] {
        let mut a = p.auto("c");
        a.measure(WINDOW, |_| Err("device\nlost".into()));
        assert_eq!((a.level(None), p.auto("c").wanted(WINDOW).is_some()), (Medium, again));
    }
    // the program died of it: not again
    let p = Place::new("died");
    let file = p.0.join(FILE);
    let mut died = String::new();
    p.auto("c").measure(WINDOW, |_| {
        died = std::fs::read_to_string(&file).unwrap();
        Err("".into())
    });
    std::fs::write(&file, &died).unwrap();
    for _ in 0..2 {
        let a = p.auto("c");
        assert_eq!((a.level(None), a.wanted(WINDOW)), (Medium, None));
    }
    // a folder that cannot be written: the game goes on
    let mut a = Auto::new(p.0.join("no/such").join(FILE), "c", false, |_| {});
    a.measure(WINDOW, |_| Ok(times(&WEAK)));
    assert_eq!(a.level(None), Low);
}

#[test]
fn a_second_measurement_that_fails_or_dies_keeps_the_level() {
    let p = Place::new("second");
    p.start(WINDOW, &WEAK);
    let before = std::fs::read_to_string(p.0.join(FILE)).unwrap();
    let mut a = p.auto("c");
    a.measure(WINDOW, |_| Err("no".into()));
    assert_eq!((a.level(None), a.wanted(WINDOW)), (Low, None));
    std::fs::write(p.0.join(FILE), before.replace("confirmed = no", "confirmed = measuring")).unwrap();
    let a = p.auto("c");
    assert_eq!((a.level(None), a.wanted(WINDOW)), (Low, None));
}

#[test]
fn a_slow_race_takes_auto_down_one_level_and_the_next_start_measures_once() {
    let p = Place::new("down");
    let (mut a, _) = p.start(WINDOW, &FAST);
    assert_eq!(run(&mut a, 16.7), High);
    assert_eq!(run(&mut a, 25.0), Medium);
    for _ in 0..5 {
        assert_eq!(run(&mut a, 4.0), Medium, "fast races do not take it up");
    }
    // measured again: up to the level that ran slow, for one more try
    let (mut a, measured) = p.start(WINDOW, &FAST);
    assert!(measured && a.level(None) == High);
    assert_eq!(run(&mut a, 25.0), Medium);
    for _ in 0..3 {
        let (a, measured) = p.start(WINDOW, &FAST);
        assert!(!measured && a.level(None) == Medium, "it does not bounce");
    }
    // Medium has its own second try, and High is out for good
    let (mut a, _) = p.start(WINDOW, &FAST);
    assert_eq!(run(&mut a, 25.0), Low);
    let (mut a, measured) = p.start(WINDOW, &FAST);
    assert!(measured && a.level(None) == Medium);
    assert_eq!(run(&mut a, 25.0), Low);
    assert_eq!(run(&mut a, 25.0), Low);
    let (a, measured) = p.start(WINDOW, &FAST);
    assert!(!measured && a.level(None) == Low);
}

#[test]
fn a_level_found_slow_again_stays_down_and_never_goes_above_the_slow_one() {
    // the second measurement agrees with the race
    let p = Place::new("agrees");
    let (mut a, _) = p.start(WINDOW, &FAST);
    run(&mut a, 25.0);
    let (a, measured) = p.start(WINDOW, &MIDDLE);
    assert!(measured && a.level(None) == Medium);
    assert!(!p.start(WINDOW, &FAST).1);
    // slow on Medium before the first result was confirmed: not above Medium
    let p = Place::new("capped");
    let (mut a, _) = p.start(WINDOW, &MIDDLE);
    assert_eq!(run(&mut a, 25.0), Low);
    let (a, measured) = p.start(WINDOW, &FAST);
    assert!(measured && a.level(None) == Medium);
    assert!(!p.start(WINDOW, &FAST).1);
}

#[test]
fn the_players_level_is_used_and_teaches_nothing() {
    let p = Place::new("set");
    let (mut a, _) = p.start(WINDOW, &FAST);
    race(&mut a.watch, 40.0, &[50.0], 60.0);
    a.race_over(Some(High), High, WINDOW);
    assert_eq!((a.level(None), a.level(Some(Low)), a.wanted(WINDOW)), (High, Low, None));
    // the note forgotten in Options: a slow race after it does not write it again
    forget(&p.0.join(FILE)).unwrap();
    assert_eq!(run(&mut a, 25.0), Medium);
    assert!(!p.0.join(FILE).exists());
}

#[test]
fn a_much_larger_picture_is_measured_at_the_next_start() {
    let big = (3840, 2160);
    let p = Place::new("larger");
    let (mut a, _) = p.start(WINDOW, &FAST);
    // 1.44 times the pixels: the same; more: the next start, at that size, also when its window is small again
    a.race_over(None, High, (1920, 1080));
    assert_eq!(p.auto("c").wanted(WINDOW), None);
    a.race_over(Some(Low), Low, big);
    a.race_over(None, High, (2560, 1440));
    assert_eq!((a.level(None), p.auto("c").wanted(WINDOW)), (High, Some(big)));
    // the new result takes the place of the old one, and is confirmed like a first one
    let (a, _) = p.start(WINDOW, &MIDDLE);
    assert_eq!((a.level(None), a.wanted(WINDOW)), (Medium, Some(big)));
    let (a, _) = p.start(WINDOW, &WEAK);
    assert_eq!((a.level(None), a.wanted(WINDOW), a.wanted(big)), (Medium, None, None));
    // a window that opens larger is measured at once, and a smaller one never
    let p = Place::new("opens");
    p.start(WINDOW, &FAST);
    assert_eq!(p.auto("c").wanted(big), Some(big));
    assert_eq!(p.auto("c").wanted((640, 360)), None);
}

#[test]
fn a_limit_or_the_display_is_not_slowness() {
    assert!(!slow(60.0, &[16.67], 60.0));
    assert!(slow(60.0, &[20.0], 60.0));
    // a limit of 30, a display of 50 Hz
    assert!(!slow(60.0, &[33.3], 30.0) && slow(60.0, &[45.0], 30.0));
    assert!(!slow(60.0, &[20.0], 50.0));
    // 60 on a display of 75 Hz: one refresh, one refresh, one, two
    assert!(!slow(60.0, &[13.33, 13.33, 13.33, 26.67], 60.0));
    // 100 a second where 144 could be: above what the levels are for
    assert!(!slow(60.0, &[10.0], 144.0));
    // vsync at 60 that misses every other refresh
    assert!(slow(60.0, &[16.67, 33.33], 60.0));
}

#[test]
fn hitches_pauses_loading_and_short_races_do_not_count() {
    // one picture of 300 ms every 10 s
    let mut gaps = vec![16.67; 580];
    gaps.push(300.0);
    assert!(!slow(60.0, &gaps, 60.0));
    assert!(!slow(15.0, &[40.0], 60.0), "too short");
    // the start is slow, the race is not
    let mut w = Watch::default();
    race(&mut w, 2.5, &[100.0], 60.0);
    race(&mut w, 30.0, &[16.67], 60.0);
    assert!(!w.over().unwrap().was_slow());
    // paused, behind another window, loading
    let mut w = Watch::default();
    let mut now = Instant::now();
    for _ in 0..600 {
        w.shown(now, false, 0.0, 60.0);
        now += Duration::from_millis(100);
    }
    assert_eq!(w.over(), None);
    // the wait for the game's own ticks is no drawing
    for (waited, is) in [(0.0, true), (0.01, false)] {
        let mut w = Watch::default();
        for k in 0..2000 {
            w.shown(now + Duration::from_millis(26) * k, true, waited, 60.0);
        }
        assert_eq!(w.over().unwrap().was_slow(), is);
    }
    // asleep between two pictures
    let mut w = Watch::default();
    race(&mut w, 30.0, &[16.67], 60.0);
    w.shown(now + Duration::from_secs(3600), true, 0.0, 60.0);
    assert_eq!(w.over().unwrap().slow, 0);
}
