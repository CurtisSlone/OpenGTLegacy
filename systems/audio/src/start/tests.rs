use super::*;

/// The race flow's moments: three beeps a second apart, then the start.
const CUES: [i32; 4] = [180, 120, 60, 0];

fn pairs(n: usize) -> Arc<Pairs> {
    let side = |n: usize| Side {
        effect: Effect { volume: 0x4000, pitch: 4096, samples: vec![0; n].into(), loop_start: None },
        gain: [1.0, 0.0],
    };
    Arc::new(Pairs { beep: vec![side(n)], go: vec![side(n + 1)] })
}

/// The lengths of the recordings a countdown by two steps a tick plays, and when.
fn run(s: &mut Start, root: &str, from: i32) -> Vec<(i32, usize)> {
    let mut out = Vec::new();
    for k in 0..from / 2 + 20 {
        let to_go = from - 2 * k;
        for c in s.frame(Some(to_go), &CUES, Path::new(root)) {
            if let Command::Start { source: Source::Samples { data, .. }, voice, .. } = c {
                assert_eq!(voice, START_VOICES[0]);
                out.push((to_go, data.len()));
            }
        }
    }
    out
}

#[test]
fn three_beeps_and_the_start_in_the_cars_own_title() {
    let mut s = Start { sounds: vec![("gt4".into(), pairs(40))], other: Some(pairs(20)), last: None };
    assert_eq!(run(&mut s, "gt4", 360), [(178, 40), (118, 40), (58, 40), (-2, 41)]);
    // the next race, with no word of the end of the last: GT1's car has GT2's; its hold is the base one
    assert_eq!(run(&mut s, "gt1", 180), [(178, 20), (118, 20), (58, 20), (-2, 21)]);
    s.over();
    // a rolling start has the last alone
    assert_eq!(run(&mut s, "gt4", 0), [(-2, 41)]);
    s.over();
    // the picture came a little late: the beep too; much later: not at all
    assert_eq!(run(&mut s, "gt4", 170)[0], (170, 40));
    s.over();
    assert_eq!(run(&mut s, "gt4", 150)[0], (118, 40));
    s.over();
    assert!(s.frame(Some(-100), &CUES, Path::new("gt4")).is_empty(), "long after the start");
    assert!(Start::default().frame(Some(-1), &CUES, Path::new("gt4")).is_empty());
}

/// A bank with one effect program of two keys and one sequence that plays both.
fn bank() -> Vec<u8> {
    let mut b = vec![0u8; 0x100];
    b[..4].copy_from_slice(b"INST");
    b[0x14..0x18].copy_from_slice(&0x100u32.to_le_bytes());
    b[0x3C] = 0x60; // slot 3 at 0x80
    b[0x44] = 0x90; // slot 5 at 0xB0
    b[0x80..0x90].copy_from_slice(&[0, 0, 5, 0, 0, 0, 9, 0, 0, 0xA0, 41, 110, 0, 0x80, 0, 0xA0]);
    b[0x90..0x98].copy_from_slice(&[40, 110, 0, 0x80, 0, 0xFF, 0x2F, 0]);
    b[0xB0..0xB4].copy_from_slice(&[0, 0, 4, 0]);
    b[0xB4..0xBC].copy_from_slice(&[0xFF, 127, 0x40, 0, 12, 127, 40, 41]);
    b[0xBC..0xCC].copy_from_slice(&[0, 10, 52, 0, 0x80, 0, 2, 0, 0, 0, 0, 0, 127, 0x7F, 12, 0x7F]);
    b[0xCC..0xDC].copy_from_slice(&[0, 10, 53, 0, 0x80, 0, 0, 0, 0, 0, 0, 0, 64, 0, 12, 0x7F]);
    let mut f = [0u8; 48];
    f[1] = 1;
    f[17] = 1;
    f[33] = 1;
    b.extend(f);
    b
}

#[test]
fn gt4s_count_is_a_sequence_of_two_notes() {
    let b = bank();
    let n = notes(&b, 0x0201_0000).unwrap();
    assert_eq!(n, [Note { key: 41, velocity: 110, program: 0 }, Note { key: 40, velocity: 110, program: 0 }]);
    let source = || BankSource { part: "p".into(), file: 0, offset: 0, data: 0 };
    let [(a, left), (c, right)] = [0, 1].map(|k| tone(&b, &n[k], source()).unwrap());
    assert_eq!((a.offset, a.pitch, left), (0, 2048, -1.0));
    assert_eq!((c.offset, c.pitch, right), (16, 2048, 1.0));
    assert_eq!((a.volume, c.volume), ((64.0 * 110.0 / 16129.0 * 16384.0) as i16, (110.0 / 127.0 * 16384.0) as i16));
    assert!(notes(&b, 0x0201_0100).is_err() && notes(&b, 0x0200_0000).is_err() && notes(&b[..0x8C], 0x0201_0000).is_err());
    assert!(tone(&b, &Note { key: 42, ..n[0] }, source()).is_err());
}
