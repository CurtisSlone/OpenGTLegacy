use super::*;
use crate::ghost::RATE;
use replay::{CarFrame, WheelFrame};

/// A lap of `seconds` like a driven one: a car round an oval with speed, height and lean changes.
pub(crate) fn lap(seconds: f64, seed: f64) -> Ghost {
    let mut track = Track::new(RATE, [[0.31, 0.2, 0.1], [0.32, 0.22, 0.1]]);
    let n = (seconds * 30.0) as usize + 3;
    for i in 0..n {
        let t = i as f64 / 30.0;
        let a = t * 0.12 + seed;
        let (s, c) = a.sin_cos();
        let lean = 0.03 * (t * 1.7 + seed).sin();
        track.push(&CarFrame {
            position: [
                300.0 * c + 3.0 * (t * 0.9).sin(),
                4.0 * (a * 3.0).sin() + 0.4,
                180.0 * s + 2.0 * (t * 1.3).cos(),
            ],
            rotation: [[c, lean * s, -s], [-lean, 1.0, 0.0], [s, lean * c, c]],
            wheels: core::array::from_fn(|k| WheelFrame {
                steer: if k < 2 { 0.2 * (t * 0.8).sin() } else { 0.0 },
                spin: (t * 80.0) % std::f64::consts::TAU,
                place: [
                    if k % 2 == 0 { 0.75 } else { -0.75 },
                    -0.2 + 0.02 * (t * 6.0 + k as f64).sin(),
                    if k < 2 { 1.3 } else { -1.3 },
                ],
                camber: 0.01,
            }),
            light_row: 0,
            braking: (t as u64).is_multiple_of(7),
            shine: 1.0,
        });
    }
    track.set_origin(0.4);
    Ghost {
        lap_ms: (seconds * 1000.0) as u32,
        splits: [Some(20_000), Some(41_000), None],
        track,
    }
}

fn store(n: usize, seconds: f64) -> Ghosts {
    let mut g = Ghosts::default();
    for i in 0..n {
        let key = GhostKey {
            course: format!("gt2-course{:02}", i / 4),
            car: format!("gt2-car{i:03}"),
            modern: i % 2 == 1,
        };
        assert!(g.keep(key, Arc::new(lap(seconds, i as f64))));
    }
    g
}

#[test]
fn the_chunk_and_the_file_come_back() {
    let g = store(5, 12.0);
    let d = encode(&g);
    let back = decode(&d).unwrap();
    assert_eq!(back.len(), 5);
    // the same ghosts in the same order of use, and the same bytes again
    assert_eq!(encode(&back), d);
    for ((ka, a), (kb, b)) in g.by_use().into_iter().zip(back.by_use()) {
        assert_eq!(ka, kb);
        assert_eq!((a.lap_ms, a.splits), (b.lap_ms, b.splits));
        assert_eq!(a.track.len(), b.track.len());
        let (pa, pb) = (a.track.at(5.0).unwrap().frame, b.track.at(5.0).unwrap().frame);
        for k in 0..3 {
            assert!((pa.position[k] - pb.position[k]).abs() < 1e-3);
        }
    }
    let f = file_encode(&g);
    assert_eq!(&f[0..4], FILE_MAGIC);
    assert_eq!(encode(&file_decode(&f).unwrap()), d);
    assert_eq!(decode(&encode(&Ghosts::default())).unwrap().len(), 0);
}

/// The file through the save's writer and back; a damaged file is moved aside and its backup read.
#[test]
fn the_ghosts_are_kept_between_sessions() {
    use engine_core::Observer;
    let dir = std::env::temp_dir().join(format!("gtl-ghosts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(load(&dir).0.is_some_and(|g| g.is_empty()), "a new player");
    let mut w = crate::garage::Writer {
        race: Default::default(),
        file: crate::garage::file::FILE.into(),
        store: engine_storage::Store::new(&dir),
        log: |_| {},
        health: Default::default(),
    };
    for n in [2, 3] {
        w.observe(&crate::GameEvent::SaveGhosts(crate::ghost::KeptGhosts(store(n, 4.0))));
        assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
    }
    let back = load(&dir).0.unwrap();
    assert_eq!(encode(&back), encode(&store(3, 4.0)));
    std::fs::write(dir.join(FILE), b"GTLG damaged").unwrap();
    let (back, said) = load(&dir);
    assert_eq!(back.unwrap().len(), 2, "the backup's");
    assert!(said.unwrap().contains("moved aside"));
    assert_eq!(std::fs::read(dir.join("ghosts.gtlg.unread-1")).unwrap(), b"GTLG damaged");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn damaged_and_newer_data_is_refused_not_a_panic() {
    let g = store(3, 4.0);
    let d = encode(&g);
    for n in 0..d.len() {
        assert!(decode(&d[..n]).is_err(), "cut at {n}");
    }
    let mut more = d.clone();
    more.push(0);
    assert!(decode(&more).unwrap_err().contains("past the ghosts"));
    let mut newer = d.clone();
    newer[0] = 2;
    assert!(decode(&newer).unwrap_err().contains("newer"));
    let mut twice = d.clone();
    twice[2] = 200;
    assert!(decode(&twice).is_err());
    // a lap time the poses do not reach
    let mut g2 = Ghosts::default();
    let mut l = lap(4.0, 0.0);
    l.lap_ms = 60_000;
    g2.keep(
        GhostKey {
            course: "a".into(),
            car: "b".into(),
            modern: false,
        },
        Arc::new(l),
    );
    assert!(decode(&encode(&g2)).unwrap_err().contains("do not cover"));
    // every single bit of a small file: refused or read, never a panic; the CRC refuses all of them
    let f = file_encode(&store(1, 2.0));
    for i in 0..f.len() * 8 {
        let mut b = f.clone();
        b[i / 8] ^= 1 << (i % 8);
        assert!(file_decode(&b).is_err(), "bit {i}");
    }
    for n in 0..f.len() {
        assert!(file_decode(&f[..n]).is_err());
    }
    // the chunk's data alone has no CRC of its own outside the tracks: flips are read or refused
    let d = encode(&store(1, 2.0));
    for i in 0..d.len() * 8 {
        let mut b = d.clone();
        b[i / 8] ^= 1 << (i % 8);
        let _ = decode(&b);
    }
}

/// The sizes the doc gives (synthetic laps; the driven lap's size is measured by the ignored game test).
#[test]
fn sizes_with_1_20_and_100_ghosts() {
    for n in [1usize, 20, 100] {
        let g = store(n, 100.0);
        let f = file_encode(&g);
        println!(
            "{n} ghosts of 100 s: {} bytes ({:.1} KiB a ghost, {:.0} bytes a minute)",
            f.len(),
            f.len() as f64 / n as f64 / 1024.0,
            f.len() as f64 / n as f64 / 100.0 * 60.0
        );
        assert_eq!(file_decode(&f).unwrap().len(), n);
    }
    let mut g = store(120, 2.0);
    g.trim(LIMIT);
    assert_eq!(g.len(), LIMIT);
}
