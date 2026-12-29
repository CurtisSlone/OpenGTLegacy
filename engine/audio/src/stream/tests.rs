use super::*;
use crate::{Command, Mixer};

const RATE: u32 = 48_000;

fn render(m: &mut Mixer, n: usize) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; n];
    // (in pieces, as a device asks)
    for c in out.chunks_mut(480) {
        m.render(c);
    }
    out
}

fn play(m: &mut Mixer, feed: &Arc<Feed>, level: f32, fade: f32) {
    m.apply(Command::Stream(StreamCommand::Play { feed: feed.clone(), level, fade }));
}

fn flat(n: usize, v: i16) -> Arc<Feed> {
    let f = Feed::new(n);
    assert_eq!(f.write(&vec![[v, -v]; n]), n);
    f
}

fn largest_step(f: &[[f32; 2]]) -> f32 {
    f.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_feed_gives_what_went_in_also_round_its_end() {
    let f = Feed::new(8);
    let mut got = Vec::new();
    for k in 0..50i16 {
        let piece = [[k, -k], [k + 100, i16::MIN]];
        assert_eq!(f.write(&piece), 2);
        got.extend([f.next().unwrap(), f.next().unwrap()]);
        assert_eq!(got[got.len() - 2..], piece);
    }
    assert_eq!(f.next(), None);
    assert_eq!(f.write(&[[1, 1]; 20]), 8, "no more than fits");
    assert_eq!((f.room(), f.waiting(), f.played()), (0, 8, 100));
}

#[test]
fn a_stream_plays_out_and_closes_its_feed() {
    let mut m = Mixer::new(RATE);
    let f = flat(1000, 16384);
    f.finish();
    play(&mut m, &f, 0.5, 0.0);
    let out = render(&mut m, 2000);
    assert!((out[500][0] - 0.25).abs() < 1e-4 && (out[500][1] + 0.25).abs() < 1e-4);
    assert_eq!(out[1500], [0.0; 2]);
    assert!(f.is_closed() && f.ran_dry() == 0);
}

#[test]
fn a_feed_plays_at_its_own_gain() {
    let mut m = Mixer::new(RATE);
    let f = flat(1000, 8192);
    f.set_gain(1.5);
    play(&mut m, &f, 0.5, 0.0);
    let out = render(&mut m, 500);
    assert!((out[400][0] - 0.1875).abs() < 1e-4, "{:?}", out[400]);
}

#[test]
fn fades_change_over_and_hold_without_a_step() {
    let mut m = Mixer::new(RATE);
    let (a, b) = (flat(60_000, 16384), flat(60_000, 16384));
    play(&mut m, &a, 1.0, 0.1);
    let mut out = render(&mut m, 9_600);
    assert!((out[9_599][0] - 0.5).abs() < 1e-4);
    play(&mut m, &b, 1.0, 0.1);
    out.extend(render(&mut m, 9_600));
    assert!(a.is_closed() && !b.is_closed());
    m.apply(Command::Stream(StreamCommand::Hold { on: true, fade: 0.1 }));
    out.extend(render(&mut m, 9_600));
    let held = b.played();
    assert_eq!(out[out.len() - 1], [0.0; 2]);
    out.extend(render(&mut m, 4_800));
    assert_eq!(b.played(), held, "it waits where it is");
    m.apply(Command::Stream(StreamCommand::Hold { on: false, fade: 0.1 }));
    out.extend(render(&mut m, 9_600));
    assert!((out[out.len() - 1][0] - 0.5).abs() < 1e-4);
    m.apply(Command::Stream(StreamCommand::Stop { fade: 0.1 }));
    out.extend(render(&mut m, 9_600));
    assert!(b.is_closed());
    assert!(largest_step(&out) < 0.001, "{}", largest_step(&out));
}

#[test]
fn a_held_stream_can_be_stopped() {
    let mut m = Mixer::new(RATE);
    let f = flat(60_000, 1000);
    play(&mut m, &f, 1.0, 0.0);
    render(&mut m, 480);
    m.apply(Command::Stream(StreamCommand::Hold { on: true, fade: 0.01 }));
    render(&mut m, 4_800);
    m.apply(Command::Stream(StreamCommand::Stop { fade: 0.1 }));
    render(&mut m, 480);
    assert!(f.is_closed());
}

#[test]
fn a_feed_that_ran_dry_is_silent_and_comes_back_softly() {
    let mut m = Mixer::new(RATE);
    let f = Feed::new(8192);
    play(&mut m, &f, 1.0, 0.0);
    render(&mut m, 480);
    assert_eq!(f.ran_dry(), 0, "not begun yet");
    f.write(&[[16384; 2]; 1000]);
    let out = render(&mut m, 2000);
    assert_eq!(out[1999], [0.0; 2]);
    assert_eq!(f.ran_dry(), 1);
    f.write(&[[16384; 2]; 4000]);
    let out = render(&mut m, 3000);
    assert!(largest_step(&out) < 0.001 && out[2999][0] > 0.49);
}

#[test]
fn a_resampled_tone_keeps_its_pitch_and_level_in_any_pieces() {
    for (from, to) in [(37_800, 48_000), (44_100, 48_000), (44_100, 44_100), (48_000, 44_100)] {
        let tone = |k: usize| (k as f64 / f64::from(from) * 1000.0 * std::f64::consts::TAU).sin() * 16_000.0;
        let input: Vec<[i16; 2]> = (0..from as usize).map(|k| [tone(k) as i16, -tone(k) as i16]).collect();
        let run = |piece: usize| {
            let (mut r, mut out) = (Resampler::new(from, to), Vec::new());
            input.chunks(piece).for_each(|c| r.push(c, &mut out));
            r.finish(&mut out);
            out
        };
        let out = run(2016);
        assert_eq!(out, run(77), "{from} to {to}");
        assert!((out.len() as i64 - i64::from(to)).abs() <= 2, "{from} to {to}: {}", out.len());
        // every sample is the tone's, as it is at that time
        let worst = (100..out.len() - 100)
            .map(|k| (k as f64 / f64::from(to) * 1000.0 * std::f64::consts::TAU).sin() * 16_000.0 - f64::from(out[k][0]))
            .fold(0.0, |a: f64, e| a.max(e.abs()));
        assert!(worst < 16.0, "{from} to {to}: off by {worst}");
    }
}
