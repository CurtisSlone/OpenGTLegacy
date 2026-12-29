use super::*;
use engine_storage::bytes::crc32;
use career::parts::roll::Today;

fn sample() -> Garage {
    let mut a = OwnedCar::stock("gt2-nr33n", Came::Imported);
    a.body = Some("gt2-nr33r".into());
    a.color = Some(3);
    a.setup = Some([7; SETUP_SIZE]);
    let mut parts_made = 0;
    a.parts = from_bits(1 << 34 | 1, &mut parts_made);
    a.value = Some(65_000);
    a.dirt = 12;
    let mut b = OwnedCar::stock("gt4-cizt0001", Came::Test);
    b.mileage_m = Some(12_345);
    b.day = Some(9);
    Garage {
        cars: vec![a, b],
        current: Some(1),
        parts_made,
        ..Garage::default()
    }
}

/// A name is the one thing that makes a version 13 file; without it the bytes are what they were.
#[test]
fn a_career_has_a_name_or_the_bytes_it_had() {
    let g = sample();
    let plain = encode(&g);
    assert_eq!(plain[4], VERSION_PLAIN as u8);
    let named = Garage { name: Some("Zwölf".into()), ..g.clone() };
    let b = encode(&named);
    assert_eq!((decode(&b).unwrap(), b[4]), (named, VERSION_NAME as u8));
    // the chunk is the last one: without it and with the old version it is the old file
    let cut = b.len() - (8 + 2 + "Zwölf".len());
    assert_eq!(b[12..cut], plain[12..]);
    let mut old = b.clone();
    old[4] = VERSION_VENDORS as u8;
    assert!(decode(&old).unwrap_err().contains("NAME"));
}

/// A one-off owned, or one bought and sold again, makes a version 14 file; without one the bytes are what they were.
#[test]
fn a_one_off_is_kept_as_it_was_made_and_sold_out_stays_sold_out() {
    let mut g = Garage { name: Some("Zwölf".into()), ..sample() };
    g.events.seed = 7;
    let plain = encode(&g);
    assert_eq!(plain[4], VERSION_NAME as u8);
    let draw = |w: &str| g.events.draw64(w);
    let s = (0..).find_map(|p| oneoff::of_period(p, &draw)).unwrap();
    let mut make = s.make.clone();
    // (a word list of another day: the part keeps its name)
    make.one_off.as_mut().unwrap().name = "Older Name".into();
    let mut owned = g.clone();
    owned.parts_made += 1;
    owned.loose.push(Part { id: owned.parts_made, make: Some(make), paid: Some(12), ..Part::blank(s.kind, s.stage) });
    let b = encode(&owned);
    assert_eq!((b[4], decode(&b).as_ref()), (VERSION_ONE_OFFS as u8, Ok(&owned)));
    assert_eq!(encode(&decode(&b).unwrap()), b);
    // a file cut inside the part is refused, whatever its length says
    let part = |cut: usize| {
        let d = encode_parts(&owned);
        decode_parts(&d[..d.len() - cut], &mut owned.cars.clone(), &[], VERSION_ONE_OFFS)
    };
    assert!(part(0).is_ok() && (1..40).all(|n| part(n).is_err()));
    // an older build's version does not hold one
    assert!(decode_parts(&encode_parts(&owned), &mut owned.cars.clone(), &[], VERSION_NAME).is_err());
    let gone = Garage { one_off_bought: Some(3), ..g.clone() };
    let b = encode(&gone);
    assert_eq!((b[4], decode(&b).as_ref()), (VERSION_ONE_OFFS as u8, Ok(&gone)));
    let mut old = b.clone();
    old[4] = VERSION_NAME as u8;
    assert!(decode(&old).unwrap_err().contains("ONCE"));
    assert_eq!(b[12..b.len() - 12], plain[12..]);
}

#[test]
fn a_garage_round_trips_and_damage_is_refused() {
    let g = sample();
    let b = encode(&g);
    assert_eq!(decode(&b).unwrap(), g);
    assert_eq!(encode(&decode(&b).unwrap()), b, "the same garage, the same bytes");
    assert_eq!(decode(&encode(&Garage::default())).unwrap(), Garage::default());
    // a flipped byte: the CRC
    let mut bad = b.clone();
    let k = bad.len() - 3;
    bad[k] ^= 1;
    assert!(decode(&bad).unwrap_err().contains("CRC"));
    // a newer version
    let mut newer = b.clone();
    newer[4] = VERSION as u8 + 1;
    assert!(decode(&newer).unwrap_err().contains("newer"));
    // the hex text of the recording
    assert_eq!(unhex(&hex(&b)).unwrap(), b);
}

#[test]
fn best_laps_round_trip_and_leave_other_saves_alone() {
    let plain = encode(&sample());
    let mut g = sample();
    g.best_laps.insert(("gt2-laguna".into(), "gt2-nr33n".into()), 95_305);
    g.best_laps.insert(("gt4-suzuka".into(), "gt4-cizt0001".into()), 130_002);
    let b = encode(&g);
    assert_eq!(decode(&b).unwrap(), g);
    assert_eq!(encode(&decode(&b).unwrap()), b);
    // no best laps: the same bytes as before the chunk existed
    assert!(!plain.windows(4).any(|w| w == b"BEST"));
    assert_eq!(&b[..4], MAGIC);
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 1);
}

/// C1: credits and day round trip in `PROG` (version 2); a new career's file has no `PROG` and stays version 1
/// with the bytes it had before C1.
#[test]
fn progress_round_trips_and_a_new_career_keeps_its_bytes() {
    let plain = encode(&sample());
    assert!(!plain.windows(4).any(|w| w == b"PROG"));
    assert_eq!(u16::from_le_bytes([plain[4], plain[5]]), 1);
    let mut g = sample();
    g.progress.spend(2_500).unwrap();
    g.progress.advance_days(41);
    let b = encode(&g);
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 2);
    let back = decode(&b).unwrap();
    assert_eq!(back, g);
    assert_eq!((back.progress.credits, back.progress.day), (7_500, 42));
    assert_eq!(encode(&back), b);
    // back to a new career's values: the version-1 bytes again
    g.progress = Progress::default();
    assert_eq!(encode(&g), plain);
    // a big amount past GT2's clamp
    let mut g = Garage::default();
    g.progress.credits = 5_000_000_000;
    assert_eq!(decode(&encode(&g)).unwrap(), g);
}

/// C7: the events round trip in `EVNT` (version 6); without them a file keeps its bytes.
#[test]
fn events_round_trip_and_leave_other_saves_alone() {
    let plain = encode(&sample());
    assert!(!plain.windows(4).any(|w| w == b"EVNT"));
    let mut g = sample();
    g.events.seed = 0x1234_5678_9ABC_DEF0;
    g.events.finished("gt2-event-snd0001", 4, &[]);
    g.events.finished("gt2-event-gta0001", 1, &["gt2-m2m5n".into()]);
    let b = encode(&g);
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 6);
    assert_eq!(decode(&b).unwrap(), g);
    assert_eq!(encode(&decode(&b).unwrap()), b);
    // a win that is no first place is refused
    g.events.results.entry("gt2-event-snd0001".into()).or_default().wins = 1;
    assert!(decode(&encode(&g)).unwrap_err().contains("EVNT"));
    g.events = EventLog::default();
    assert_eq!(encode(&g), plain);
}

/// C8: the license tests round trip in `LICN` (version 7).
#[test]
fn license_tests_round_trip() {
    let mut g = sample();
    let plain = encode(&g);
    let put = |g: &mut Garage, id: &str, grade, near_misses, best| {
        g.events.tests.insert(id.into(), TestResult { grade, near_misses, best });
    };
    put(&mut g, "gt2-event-ljb00", Some(0), 0, Some((38_600, 9_012)));
    put(&mut g, "gt2-event-ljb01", None, 2, Some((40_113, 8_000)));
    put(&mut g, "gt2-event-ljb02", Some(3), 10, Some((40_000, 8_000)));
    let b = encode(&g);
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 7);
    assert_eq!(decode(&b).unwrap(), g);
    // a medal without a time is refused
    put(&mut g, "gt2-event-ljb03", Some(1), 0, None);
    assert!(decode(&encode(&g)).unwrap_err().contains("LICN"));
    g.events.tests.clear();
    assert_eq!(encode(&g), plain);
}

/// The Machine Test's bests round trip in `MTST` (version 10); without them a file keeps its bytes.
#[test]
fn machine_tests_round_trip() {
    let mut g = sample();
    let plain = encode(&g);
    g.machine.insert(("gt2-nr33n".into(), 0), MachineResult { ms: 13_400, top: 10_512 });
    g.machine.insert(("gt4-cizt0001".into(), 2), MachineResult { ms: 71_000, top: 12_001 });
    let b = encode(&g);
    assert_eq!(u16::from_le_bytes([b[4], b[5]]), 10);
    assert_eq!(decode(&b).unwrap(), g);
    g.machine.insert(("gt2-nr33n".into(), 3), MachineResult { ms: 1, top: 1 });
    assert!(decode(&encode(&g)).unwrap_err().contains("MTST"), "a run that is none");
    g.machine.clear();
    assert_eq!(encode(&g), plain);
}

/// The bytes of `g`'s file with its `PROG` data replaced by `data` (the CRC made right again).
fn with_prog(g: &Garage, data: &[u8]) -> Vec<u8> {
    let b = encode(g);
    let at = b.windows(4).position(|w| w == b"PROG").unwrap();
    let mut out = b[..at].to_vec();
    out.extend_from_slice(b"PROG");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    let crc = crc32(&out[12..]);
    out[8..12].copy_from_slice(&crc.to_le_bytes());
    out
}

#[test]
fn a_damaged_prog_is_refused() {
    let mut g = sample();
    g.progress.earn(1).unwrap();
    assert!(decode(&with_prog(&g, &[1, 0, 0, 0])).unwrap_err().contains("PROG: short"));
    assert!(decode(&with_prog(&g, &[0; 13])).unwrap_err().contains("past the credits"));
    // a PROG in a version-1 file
    let mut v1 = encode(&g);
    v1[4] = 1;
    assert!(decode(&v1).is_err());
    // two PROG chunks
    let mut two = encode(&g);
    let at = two.windows(4).position(|w| w == b"PROG").unwrap();
    let chunk = two[at..].to_vec();
    two.extend_from_slice(&chunk);
    let crc = crc32(&two[12..]);
    two[8..12].copy_from_slice(&crc.to_le_bytes());
    assert!(decode(&two).unwrap_err().contains("two PROG"));
}

/// `g`'s file with its `PART` data replaced by `data` and its version by `version` (the CRC made right again).
fn with_part(g: &Garage, data: &[u8], version: u8) -> Vec<u8> {
    let b = encode(g);
    let at = b.windows(4).position(|w| w == b"PART").unwrap();
    let mut out = b[..at].to_vec();
    out.extend_from_slice(b"PART");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out[4] = version;
    let crc = crc32(&out[12..]);
    out[8..12].copy_from_slice(&crc.to_le_bytes());
    out
}

/// The sample with a part bought, one that came with the second car, and a loose one.
fn with_parts() -> Garage {
    use cardb::shop::Item;
    let mut g = sample();
    let part = |id, i, o, paid| Part::standard(id, Item::new(i).unwrap(), o, paid);
    g.cars[0].parts.push(part(3, 46, Origin::Shop, Some(4_500)));
    g.cars[1].parts.push(part(6, 39, Origin::Car, Some(0)));
    g.loose.push(part(5, 10, Origin::Prize, None));
    g.parts_made = 7;
    g
}

/// P0a: the parts round trip in `PART` (version 3); parts that are only GT2's owned bits write no `PART`, so a
/// save from before parts were instances keeps its bytes, and reads with its parts.
#[test]
fn parts_round_trip_and_owned_bits_alone_keep_their_bytes() {
    let old = encode(&sample());
    assert!(!old.windows(4).any(|w| w == b"PART"));
    assert_eq!(old[4], 1);
    // the bytes pinned: the file `sample()` gave before P0a (main 1350c51)
    assert_eq!((old.len(), crate::record::fnv1a(&old)), SAMPLE_BEFORE_P0A);
    let back = decode(&old).unwrap();
    assert_eq!(back.cars[0].owned_bits(), 1 << 34 | 1);
    assert_eq!(back.parts_made, 2);
    let ids: Vec<(u32, &str, Origin)> =
        back.cars[0].parts.iter().map(|p| (p.id, p.kind.as_str(), p.origin)).collect();
    assert_eq!(ids, [(1, "asc", Origin::Gt2Save), (2, "racing_modification", Origin::Gt2Save)]);

    let g = with_parts();
    let b = encode(&g);
    assert_eq!(b[4], 3);
    assert_eq!(decode(&b).unwrap(), g);
    assert_eq!(encode(&decode(&b).unwrap()), b);
    // every way an instance can say more than a bit is kept
    for change in [
        |g: &mut Garage| g.parts_made += 1,
        |g: &mut Garage| g.cars[0].parts[0].paid = Some(0),
        |g: &mut Garage| g.cars[0].parts[0].origin = Origin::Dealer,
        |g: &mut Garage| g.cars[0].parts.reverse(),
        |g: &mut Garage| g.cars[0].parts[1].kind = "nos".into(),
    ] {
        let mut g = sample();
        change(&mut g);
        assert_eq!(decode(&encode(&g)).unwrap(), g);
    }
    // with money too: PROG and PART, version 3
    let mut h = g.clone();
    h.progress.earn(5).unwrap();
    assert_eq!(decode(&encode(&h)).unwrap(), h);
}

/// The length and FNV-1a of [`sample`]'s file as main 1350c51 writes it.
const SAMPLE_BEFORE_P0A: (usize, u64) = (246, 0xfce2_8b7d_486f_7a87);

#[test]
fn a_damaged_part_chunk_is_refused() {
    let g = with_parts();
    let d = encode_parts(&g);
    let refused = |d: &[u8], v: u8, why: &str| {
        let e = decode(&with_part(&g, d, v)).unwrap_err();
        assert!(e.contains(why), "{e} (wanted {why})");
    };
    assert_eq!(decode(&with_part(&g, &d, 3)).unwrap(), g);
    // cut anywhere: short
    for n in 0..d.len() {
        refused(&d[..n], 3, "PART: short");
    }
    refused(&[&d[..], &[0]].concat(), 3, "past the parts");
    refused(&d, 1, "version 1");
    refused(&d, 2, "version 2");
    // the first part: id at 8, car at 12, kind "asc" at 16..21, stage, grade, origin, flags, modifiers
    let put = |at: usize, x: u8| {
        let mut d = d.clone();
        d[at] = x;
        d
    };
    refused(&put(8, 0), 3, "part id 0");
    refused(&put(8, 2), 3, "part id 2");
    refused(&put(8, 9), 3, "part id 9");
    refused(&put(12, 2), 3, "car 2");
    refused(&put(12, 1), 3, "GARG says");
    refused(&put(18, b'z'), 3, "GARG says");
    refused(&put(21, 0), 3, "stage 0");
    refused(&put(22, 1), 3, "grade 1");
    refused(&put(23, 5), 3, "origin 5");
    refused(&put(24, 2), 3, "flags");
    refused(&put(25, 1), 3, "modifiers");
    let mut two = encode(&g);
    let at = two.windows(4).position(|w| w == b"PART").unwrap();
    let chunk = two[at..].to_vec();
    two.extend_from_slice(&chunk);
    let crc = crc32(&two[12..]);
    two[8..12].copy_from_slice(&crc.to_le_bytes());
    assert!(decode(&two).unwrap_err().contains("two PART"));
}

/// Graded parts round trip with their make and which one is on, in a version 8 file; a Standard part keeps its bytes.
#[test]
fn graded_parts_round_trip() {
    let graded = |id, serial: &str| {
        let (kind, stage, make) = career::parts::decode(serial).unwrap();
        Part { id, kind: kind.into(), stage, make: Some(make), origin: Origin::Prize, paid: None }
    };
    let serial = |brand: &str, kind: &str, stage| {
        let b = career::parts::brand(brand).unwrap();
        let m = career::parts::roll(b, kind, stage, &|w| crate::record::fnv1a(w.as_bytes())).unwrap();
        career::parts::serial(kind, stage, &m).unwrap()
    };
    let mut g = with_parts();
    let (a, b) = (serial("CV", "na_tune", 2), serial("KX", "tires", 4));
    g.parts_made = 12;
    g.cars[0].parts.extend([graded(8, &a), graded(9, &b), graded(10, &b)]);
    g.cars[0].graded_on = vec![8, 10];
    g.loose.push(graded(12, &a));
    let f = encode(&g);
    assert_eq!(f[4], 8);
    let back = decode(&f).unwrap();
    assert_eq!(back, g);
    assert_eq!(back.cars[0].graded_of("tires").map(|p| p.id), Some(10));
    assert_eq!(back.cars[0].parts[3].serial(), Some(a));
    assert!(!back.cars[0].totals().is_empty());
    // the mask GT2 knows holds the Standard parts only
    assert_eq!(back.cars[0].owned_bits(), with_parts().cars[0].owned_bits());
    // an older version's file cannot hold them, and two of a kind cannot be on
    let d = encode_parts(&g);
    assert!(decode(&with_part(&g, &d, 7)).unwrap_err().contains("grade"));
    let mut two = g.clone();
    two.cars[0].graded_on = vec![8, 9, 10];
    assert!(decode(&encode(&two)).unwrap_err().contains("two tires fitted"));
    for n in 0..d.len() {
        assert!(decode(&with_part(&g, &d[..n], 8)).is_err(), "cut at {n}");
    }
    // a kit's piece: version 9, its amounts the table's
    let (id, _, p) = career::parts::kit::pieces().nth(5).unwrap();
    g.loose.push(Part { id: 11, make: id.make(), origin: Origin::Prize, ..Part::blank(p.kind, p.stage) });
    let f = encode(&g);
    assert_eq!((f[4], decode(&f).unwrap()), (9, g.clone()));
    let d = encode_parts(&g);
    assert!(decode(&with_part(&g, &d, 8)).unwrap_err().contains("grade"));
    let mut wrong = d.clone();
    *wrong.last_mut().unwrap() += 1;
    assert!(decode(&with_part(&g, &wrong, 9)).unwrap_err().contains("piece"), "another piece's part");
    assert!(decode(&with_part(&g, &d[..d.len() - 1], 9)).is_err());
}

/// A dealer's exclusive round trips in a version 11 file, on a car and loose, with or without `MTST`; without one a
/// file keeps its version and bytes, and a version 10 file (or a build that reads up to 10) has none.
#[test]
fn exclusives_round_trip() {
    let exclusive = |id, line: usize, k: usize| {
        let l = &career::parts::exclusive::LINES[line];
        let p = &l.parts[k];
        let make = Some(l.roll(p, &|w| crate::record::fnv1a(w.as_bytes())));
        Part { id, make, origin: Origin::Dealer, paid: Some(9_000), ..Part::blank(p.kind, p.stage) }
    };
    let plain = with_parts();
    let was = encode(&plain);
    let mut g = plain.clone();
    g.parts_made = 12;
    g.cars[0].parts.push(exclusive(8, 0, 0));
    g.cars[0].graded_on = vec![8];
    g.loose.push(exclusive(12, 4, 2));
    let f = encode(&g);
    assert_eq!((f[4], decode(&f).unwrap()), (11, g.clone()));
    assert_eq!(encode(&decode(&f).unwrap()), f);
    let d = encode_parts(&g);
    assert!(decode(&with_part(&g, &d, 10)).unwrap_err().contains("grade"));
    for n in 0..d.len() {
        assert!(decode(&with_part(&g, &d[..n], 11)).is_err(), "cut at {n}");
    }
    g.machine.insert(("gt2-nr33n".into(), 0), MachineResult { ms: 13_400, top: 10_512 });
    assert_eq!((encode(&g)[4], decode(&encode(&g)).unwrap()), (11, g.clone()));
    // a kit's piece beside it
    let (_, _, p) = career::parts::kit::pieces().next().unwrap();
    let make = career::parts::kit::pieces().next().unwrap().0.make();
    g.loose.push(Part { id: 11, make, origin: Origin::Prize, ..Part::blank(p.kind, p.stage) });
    assert_eq!((encode(&g)[4], decode(&encode(&g)).unwrap()), (11, g.clone()));
    assert_eq!((was[4], encode(&plain)), (3, was.clone()));
}

/// The engine vendors' parts round trip in a version 12 file beside parts of the first generation; a version 11 file
/// (or a build that reads up to 11) has none.
#[test]
fn the_vendors_parts_round_trip() {
    let of = |id, brand: &str, kind: &str, stage, vendors| {
        let b = career::parts::brand(brand).unwrap();
        let make = career::parts::roll::roll_now(b, kind, stage, Today { vendors, makers: false }, &|w| crate::record::fnv1a(w.as_bytes()));
        Part { id, make: Some(make.unwrap()), origin: Origin::Shop, paid: Some(900), ..Part::blank(kind, stage) }
    };
    let mut g = with_parts();
    g.parts_made = 20;
    g.cars[0].parts.extend([of(8, "SH", "na_tune", 1, false), of(9, "KX", "tires", 4, true)]);
    assert_eq!(encode(&g)[4], 8, "parts of the first generation keep their version");
    for (n, brand) in ["DH", "QZ", "SH", "KR"].into_iter().enumerate() {
        for new in [of(10, brand, "na_tune", 2, true), of(10, brand, "turbo", 4, true)] {
            let mut g = g.clone();
            g.cars[0].parts.push(new);
            g.cars[0].graded_on = vec![10];
            g.loose.push(of(11, brand, "muffler", 1 + n as u8 % 3, true));
            let f = encode(&g);
            assert_eq!((f[4], decode(&f).unwrap()), (12, g.clone()));
            assert_eq!(encode(&decode(&f).unwrap()), f);
            let why = decode(&with_part(&g, &encode_parts(&g), 11)).unwrap_err();
            assert!(why.contains("grade") || why.contains("generation 2"), "{why}");
        }
    }
    // the house style is the second generation's only
    let mut old = of(12, "SH", "na_tune", 1, true);
    old.make.as_mut().unwrap().generation = 1;
    g.loose.push(old);
    assert!(decode(&encode(&g)).unwrap_err().contains("modifier"));
}

/// A part of the kinds GT2 never sold, on the car or loose, makes the file version 15, its settings go with it; a
/// garage without one keeps its bytes. A version 14 file (one-offs) is refused, not read without them.
#[test]
fn the_new_kinds_parts_round_trip() {
    let of = |id, brand: &str, kind: &str, stage| {
        let b = career::parts::brand(brand).unwrap();
        let make = career::parts::roll::roll_now(b, kind, stage, Today { vendors: true, makers: false }, &|w| crate::record::fnv1a(w.as_bytes()));
        Part { id, make: Some(make.unwrap()), origin: Origin::Shop, paid: Some(900), ..Part::blank(kind, stage) }
    };
    let mut g = with_parts();
    g.parts_made = 20;
    let old = encode(&g);
    assert_eq!(old[4], 3);
    g.loose.push(of(8, "TK", "underbody", 1));
    let f = encode(&g);
    assert_eq!((f[4], decode(&f).unwrap()), (15, g.clone()));
    assert!(!f.windows(4).any(|w| w == b"DIAL"));
    g.cars[0].parts.extend([of(9, "TK", "wing", 3), of(10, "BD", "anti_roll_bars", 2), of(11, "BD", "ballast", 1)]);
    g.cars[0].graded_on = vec![9, 10];
    g.cars[0].dials = [(9, [-5, 0]), (10, [2, 5])].into();
    let f = encode(&g);
    assert_eq!((f[4], decode(&f).unwrap()), (15, g.clone()));
    assert_eq!(encode(&decode(&f).unwrap()), f);
    let mut named = g.clone();
    named.name = Some("Two".into());
    assert_eq!((encode(&named)[4], decode(&encode(&named)).unwrap()), (15, named));
    for (version, says) in [(13, "version 13"), (14, "version 14"), (18, "newer")] {
        let mut f = f.clone();
        f[4] = version;
        let why = decode(&f).unwrap_err();
        assert!(why.contains(says) || why.contains("stage"), "{why}");
    }
    for dials in [(11, [1, 0]), (9, [6, 0]), (9, [0, 1]), (9, [0, 0]), (77, [1, 0])] {
        let mut bad = g.clone();
        bad.cars[0].dials = [dials].into();
        assert!(decode(&encode(&bad)).unwrap_err().contains("DIAL"), "{dials:?}");
    }
    // one that takes the revs down makes it 17, and 16 with it is refused
    let mut revs = g.clone();
    revs.loose.push(of(12, "CV", "rev_limiter", 1));
    let mut f = encode(&revs);
    assert_eq!((f[4], decode(&f).unwrap()), (17, revs));
    f[4] = 16;
    assert!(decode(&f).is_err());
    // with a one-off as well the file is still version 15, and has both
    let mut both = g.clone();
    let s = (0..).find_map(|p| oneoff::of_period(p, &|w: &str| both.events.draw64(w))).unwrap();
    both.parts_made += 1;
    both.loose.push(Part { id: both.parts_made, make: Some(s.make), origin: Origin::Shop, paid: Some(5), ..Part::blank(s.kind, s.stage) });
    both.one_off_bought = Some(2);
    let f = encode(&both);
    assert_eq!((f[4], decode(&f).unwrap()), (15, both.clone()));
    assert_eq!(encode(&decode(&f).unwrap()), f);
    // sold again, the file is what it was
    g.loose.pop();
    g.cars[0].parts.retain(|p| !kinds::is(&p.kind));
    (g.cars[0].graded_on, g.cars[0].dials) = Default::default();
    assert_eq!(encode(&g), old);
}

/// A part by a maker outside the engine, on the car or loose, makes the file version 16; a version 15 file with one is
/// refused. A part from before them keeps its version, though its maker is one of them now.
#[test]
fn the_other_makers_parts_round_trip() {
    let of = |id, brand: &str, kind: &str, stage, makers| {
        let b = career::parts::brand(brand).unwrap();
        let today = Today { vendors: true, makers };
        let make = career::parts::roll::roll_now(b, kind, stage, today, &|w| crate::record::fnv1a(w.as_bytes()));
        Part { id, make: Some(make.unwrap()), origin: Origin::Shop, paid: Some(900), ..Part::blank(kind, stage) }
    };
    let mut g = with_parts();
    g.parts_made = 20;
    g.loose.extend([of(8, "BK", "clutch", 1, false), of(9, "GX", "tires", 4, false)]);
    assert_eq!(encode(&g)[4], 8);
    g.loose.push(of(10, "BK", "final_drive", 1, true));
    assert_eq!(encode(&g)[4], 15);
    let was = encode(&g);
    for new in [
        of(11, "BK", "clutch", 1, true),
        of(11, "GX", "tires", 7, true),
        of(11, "HP", "final_drive", 1, true),
        of(11, "BW", "weight_reduction", 3, true),
        of(11, "PK", "tires", 1, true),
        of(11, "HM", "asc", 1, true),
        of(11, "RG", "tcs", 1, true),
        of(11, "KJ", "brake_controller", 1, true),
        of(11, "FD", "lsd", 5, true),
    ] {
        let mut g = g.clone();
        g.cars[0].parts.push(new.clone());
        g.cars[0].graded_on = vec![11];
        let f = encode(&g);
        assert_eq!((f[4], decode(&f).unwrap()), (16, g.clone()));
        assert_eq!(encode(&decode(&f).unwrap()), f);
        let why = decode(&with_part(&g, &encode_parts(&g), 15)).unwrap_err();
        assert!(why.contains("in a version 15 file"), "{why}");
        g.cars[0].graded_on.clear();
        g.loose.extend(g.cars[0].parts.pop());
        assert_eq!((encode(&g)[4], decode(&encode(&g)).unwrap()), (16, g.clone()));
        g.loose.pop();
        assert_eq!(encode(&g), was);
    }
}

/// P0a: a save whose `PART` is damaged (its CRC right) is refused, and the backup is read.
#[test]
fn a_damaged_part_chunk_reads_the_backup() {
    let dir = std::env::temp_dir().join(format!("gtl-p0a-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = engine_storage::Store::new(&dir);
    let g = with_parts();
    store.write(FILE, &encode(&g)).unwrap();
    let mut h = g.clone();
    h.cars[0].parts.pop();
    let mut d = encode_parts(&h);
    d.truncate(d.len() - 2);
    store.write(FILE, &with_part(&h, &d, 3)).unwrap();
    let (back, note) = super::super::load(&dir, 1).unwrap();
    assert_eq!(back, Some(g), "the backup's career");
    assert!(note.is_some_and(|n| n.contains("Its backup was loaded")), "the player is told");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_chunk_is_skipped() {
    let g = sample();
    let mut b = encode(&g);
    b.extend_from_slice(b"XTRA");
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&[1, 2, 3]);
    let crc = crc32(&b[12..]);
    b[8..12].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(decode(&b).unwrap(), g);
}
