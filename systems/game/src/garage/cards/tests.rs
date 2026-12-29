use super::super::import::CHECKED;
use super::*;
use crate::tests::support::quiet;
use engine_storage::bytes::crc32;
use engine_core::Observer;

/// GT2's car code of five characters.
fn code(s: &str) -> u32 {
    let a = "-0123456789abcdefghijklmnopqrstuvwxyz";
    s.chars().fold(0, |v, c| (v << 6) | a.find(c).unwrap() as u32)
}

/// A save as GT2 writes it: the header, the garage with these cars, the checksum, the rest of its four blocks.
fn save(cars: &[&str]) -> Vec<u8> {
    let mut f = vec![0u8; 4 * BLOCK];
    f[..4].copy_from_slice(b"SC\x13\x04");
    f[0x200 + 0x3C74] = cars.len() as u8;
    for (i, c) in cars.iter().enumerate() {
        let at = 0x200 + 0x3C78 + 164 * i;
        f[at..at + 4].copy_from_slice(&code(c).to_le_bytes());
        f[at + 0x8C..at + 0x90].copy_from_slice(&code(c).to_le_bytes());
        f[at + 4] = i as u8;
    }
    f[0x200 + 0x7C88..0x200 + 0x7C8C].copy_from_slice(&12_345u32.to_le_bytes());
    seal(&mut f);
    f
}

fn seal(f: &mut [u8]) {
    let sum = crc32(&f[..CHECKED]);
    f[CHECKED..CHECKED + 4].copy_from_slice(&sum.to_le_bytes());
}

fn frame(state: u8, size: usize, next: u16, name: &str) -> [u8; FRAME] {
    let mut d = [0u8; FRAME];
    d[0] = state;
    d[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    d[8..10].copy_from_slice(&next.to_le_bytes());
    d[10..10 + name.len()].copy_from_slice(name.as_bytes());
    d[127] = d.iter().fold(0, |x, c| x ^ c);
    d
}

/// A raw card with these saves; each one's blocks run from the last free one back, so that the links count.
fn card(saves: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = vec![0u8; CARD];
    b[..2].copy_from_slice(b"MC");
    for k in 1..16 {
        b[FRAME * k..FRAME * (k + 1)].copy_from_slice(&frame(0xA0, 0, 0xFFFF, ""));
    }
    let mut free = 15;
    for (name, file) in saves {
        let n = file.len() / BLOCK;
        for (i, part) in file.chunks(BLOCK).enumerate() {
            let k = free - i;
            let state = if i == 0 { 0x51 } else if i + 1 == n { 0x53 } else { 0x52 };
            let next = if i + 1 == n { 0xFFFF } else { (k - 2) as u16 };
            let name = if i == 0 { name } else { "" };
            b[FRAME * k..FRAME * (k + 1)].copy_from_slice(&frame(state, file.len(), next, name));
            b[BLOCK * k..BLOCK * (k + 1)].copy_from_slice(part);
        }
        free -= n;
    }
    b
}

const CARS: [&str; 2] = ["nr33n", "c-30n"];

/// A raw card with an American save of two cars.
pub(crate) fn us() -> Vec<u8> {
    card(&[(AMERICA, &save(&CARS))])
}

fn all(_: &[u32]) -> bool {
    true
}

fn said(b: &[u8], name: &str) -> Result<Vec<(String, usize)>, &'static str> {
    offers_in(b, name, &all)
        .map(|v| v.into_iter().map(|i| (i.name, i.garage.cars.len())).collect())
        .map_err(|w| w.said)
}

fn with(head: &[u8], size: usize, b: &[u8]) -> Vec<u8> {
    let mut v = head.to_vec();
    v.resize(size, 0);
    v.extend_from_slice(b);
    v
}

#[test]
fn the_same_save_comes_out_of_every_container() {
    let (raw, file) = (us(), save(&CARS));
    let want = offers_in(&raw, "x", &all).unwrap();
    assert_eq!(want[0].garage.cars.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["gt2-nr33n", "gt2-c-30n"]);
    assert_eq!((want[0].garage.current, want[0].credits), (Some(0), Some(12_345)));
    let single = frame(0x51, file.len(), 1, AMERICA);
    let replay = with(format!("{AMERICA}\0\0\0\0\0GT2 GAME").as_bytes(), 0x36, &file);
    for (what, b) in [
        ("gme", with(b"123-456-STD", 0xF40, &raw)),
        ("vmp", with(b"\0PMV\x80", 0x80, &raw)),
        ("mem", with(b"VgsM", 0x40, &raw)),
        ("mcs", with(&single, FRAME, &file)),
        ("psx", replay),
    ] {
        assert_eq!(offers_in(&b, "x", &all).unwrap(), want, "{what}");
    }
    // a raw single save is named by its file only
    assert_eq!(said(&file, "BASCUS-94455GAME"), Ok(vec![("BASCUS-94455GAME".into(), 2)]));
    assert_eq!(said(&file, "save.mcs"), Err(NO_SAVE));
    // the drive with a save's car reads the same files
    assert_eq!(save_in(&with(b"\0PMV", 0x80, &raw), "x").unwrap().cars.len(), 2);
}

#[test]
fn a_card_that_cannot_be_used_says_why() {
    assert_eq!(said(b"hello", "x.mcr"), Err(UNKNOWN));
    assert_eq!(said(&[], "x.mcr"), Err(UNKNOWN));
    assert_eq!(said(&vec![0; CARD], "x.mcr"), Err(UNKNOWN));
    assert_eq!(said(&card(&[]), "x.mcr"), Err(NO_SAVE));
    let other = vec![0u8; BLOCK];
    assert_eq!(said(&card(&[("BASCUS-94194GT", &other), ("BASCUS-94455REPLAY", &other)]), "x.mcr"), Err(NO_SAVE));
    assert_eq!(said(&us()[..100_000], "x.mcr"), Err(CUT));
    assert_eq!(said(&with(b"123-456-STD", 0xF40, &us()[..9_000]), "x.gme"), Err(CUT));
    // a car's byte changed, a save shorter than GT2's, too many cars under a right checksum
    let mut f = save(&CARS);
    f[0x200 + 0x3C78 + 20] ^= 1;
    assert_eq!(said(&card(&[(AMERICA, &f)]), "x.mcr"), Err(DAMAGED));
    assert_eq!(said(&card(&[(AMERICA, &save(&CARS)[..3 * BLOCK])]), "x.mcr"), Err(DAMAGED));
    let mut f = save(&CARS);
    f[0x200 + 0x3C74] = 101;
    seal(&mut f);
    assert_eq!(said(&card(&[(AMERICA, &f)]), "x.mcr"), Err(DAMAGED));
    // a block that links back to the first, to itself, out of the card
    for next in [14u16, 13, 15, 0x7FFF] {
        let mut b = us();
        b[FRAME * 14 + 8..FRAME * 14 + 10].copy_from_slice(&next.to_le_bytes());
        assert_eq!(said(&b, "x.mcr"), Err(DAMAGED), "{next}");
    }
    assert!(said(b"GT2S", "x.gt2s").is_err());
}

#[test]
fn another_region_s_save_is_taken_only_when_everything_fits() {
    let f = save(&CARS);
    for (name, region) in [("BESCES-02380GAME", Region::Europe), ("BISCPS-10116GAME", Region::Japan)] {
        let b = card(&[(name, &f)]);
        assert_eq!(said(&b, "x.mcr"), Ok(vec![("x.mcr".into(), 2)]));
        assert_eq!(offers_in(&b, "x.mcr", &|_| false).unwrap_err().said, region.unread());
        let mut odd = f.clone();
        odd[CHECKED] ^= 1;
        assert_eq!(said(&card(&[(name, &odd)]), "x.mcr"), Err(region.unread()));
        assert_eq!(said(&card(&[(name, &save(&[]))]), "x.mcr"), Err(region.unread()));
    }
    // the American one needs no car installed; two regions on one card are two offers
    assert!(offers_in(&us(), "x.mcr", &|_| false).is_ok());
    let both = card(&[(AMERICA, &f), ("BESCES-02380GAME", &save(&["nr33n"]))]);
    assert_eq!(said(&both, "a.mcr"), Ok(vec![("a.mcr (Europe)".into(), 1), ("a.mcr (America)".into(), 2)]));
    assert_eq!(offers_in(&both, "a.mcr", &|_| false).unwrap()[0].name, "a.mcr");
}

/// Cut off anywhere, or with random bytes in the header and the directory, a file gives an answer.
#[test]
fn no_file_stops_the_game() {
    let (raw, file) = (us(), save(&CARS));
    let kinds = [
        raw.clone(),
        with(b"123-456-STD", 0xF40, &raw),
        with(b"\0PMV", 0x80, &raw),
        with(&frame(0x51, file.len(), 1, AMERICA), FRAME, &file),
        file,
        b"GT2S\x02\0\0\0\0\0\0\0\0\0\0\0GARG\xff\xff\xff\xff\0\0\0\0".to_vec(),
    ];
    let mut x = 88_172_645_463_325_252u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for b in &kinds {
        for k in (0..300).chain((0..40).map(|_| next() as usize % b.len())) {
            let _ = offers_in(&b[..k.min(b.len())], AMERICA, &all);
        }
        for _ in 0..200 {
            let mut c = b.clone();
            for _ in 0..1 + next() % 30 {
                let at = next() as usize % c.len().min(0x1000);
                c[at] = next() as u8;
            }
            let _ = offers_in(&c, AMERICA, &all);
        }
    }
    for n in [16, 4096, CARD] {
        let noise: Vec<u8> = (0..n).map(|_| next() as u8).collect();
        assert!(offers_in(&noise, "x.mcr", &all).is_err());
    }
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gtl-cards-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_folder_is_read_by_what_is_in_it_and_again_when_it_changes() {
    let d = folder("look");
    let put = |n: &str, b: &[u8]| std::fs::write(d.join(n), b).unwrap();
    put("a.ddf", &us());
    put("b.mcr", b"nothing");
    put("notes.doc", b"nothing");
    put("career.gtls", &us());
    put("old.gt2s.prev", b"GT2S");
    put("card", &us());
    let mut place = Place { dir: Some(d.clone()), files: vec![d.join("gone.mcd")], ..Place::default() };
    place.listing = place.look();
    let o = place.read(&place.listing, quiet);
    assert_eq!(o.good.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["a.ddf", "card"]);
    let bad: Vec<_> = o.bad.iter().map(|r| (r.name.as_str(), r.why.as_str())).collect();
    assert_eq!(bad, [("b.mcr", UNKNOWN), ("gone.mcd", UNOPENED)]);
    assert_eq!(Offers::parse(&o.words()).unwrap(), o);
    assert_eq!(Offers::parse("").unwrap(), Offers::default());
    assert!(["+", "-61", "x61:61", "+61:a:61", "-6:61", "\u{e9}a"].iter().all(|w| Offers::parse(w).is_err()));
    // asked again: nothing while the files are the same, then what they are now, once
    let mut desk = Desk { place, log: quiet, done: Default::default() };
    let mut ask = || {
        desk.observe(&GameEvent::Cards);
        assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
        let got = desk.done.take();
        got.into_iter()
            .map(|c| match c {
                GameCommand::Cards(o) => (o.good.len(), o.bad.len()),
                o => panic!("{o:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ask(), []);
    put("c.mcd", &us());
    assert_eq!((ask(), ask()), (vec![(3, 2)], vec![]));
    std::fs::remove_file(d.join("a.ddf")).unwrap();
    assert_eq!(ask(), [(2, 2)]);
    desk.done.drop_all();
    desk.observe(&GameEvent::Cards);
    assert!(engine_storage::writer::flush(std::time::Duration::from_secs(20)));
    assert_eq!(desk.done.take().len(), 1, "an answer that was dropped comes again");
    std::fs::remove_dir_all(&d).unwrap();
}

/// The player's own cards (copies; `SAVE_CARDS` names another folder): each is read, and one cut off is refused.
#[test]
#[ignore = "needs the card copies under ~/.cache/gt-legacy/saveimport/cards"]
fn real_cards_are_read() {
    let home = || PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/gt-legacy/saveimport/cards");
    let dir = std::env::var("SAVE_CARDS").map_or_else(|_| home(), PathBuf::from);
    let (mut cards, mut slots) = (0, 0);
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let (b, name) = (std::fs::read(&p).unwrap(), name_of(&p));
        let got = offers_in(&b, &name, &all);
        println!("{name}: {:?}", got.as_ref().map(|v| v.iter().map(|i| i.garage.cars.len()).collect::<Vec<_>>()));
        if b.len() == CARD {
            cards += 1;
            let want = got.unwrap();
            assert_eq!(offers_in(&with(b"123-456-STD", 0xF40, &b), &name, &all).unwrap(), want);
            assert_eq!(offers_in(&with(b"\0PMV", 0x80, &b), &name, &all).unwrap(), want);
            assert_eq!(said(&b[..b.len() / 2], &name), Err(CUT));
        } else {
            assert!(got.is_ok());
            slots += 1;
        }
    }
    println!("{cards} cards, {slots} slot files");
    assert!(cards > 0);
}
