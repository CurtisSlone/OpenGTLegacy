//! Race prize parts and the kits' homes on the installed events.
//! The roots: `GTL_ROOTS` (colon-separated), else the shared install.
//!
//! `cargo test --release -p game --test prizes -- --ignored --nocapture`.

use std::path::PathBuf;

use game::events::book::Book;

fn roots() -> Option<Vec<PathBuf>> {
    let r: Vec<PathBuf> = match std::env::var_os("GTL_ROOTS") {
        Some(r) => std::env::split_paths(&r).collect(),
        None => {
            let shared = PathBuf::from(std::env::var_os("HOME")?).join(".cache/gt-legacy/ovol");
            ["gt2", "gt1", "gt3", "gt4"].iter().map(|t| shared.join(t)).collect()
        }
    };
    if r.iter().any(|r| !r.exists()) {
        eprintln!("SKIP: a root is missing: {r:?}");
        return None;
    }
    Some(r)
}

/// Every kit piece's home is an event of a hall, and no kit asks for an event nobody can enter.
#[test]
#[ignore = "needs the installed OVols"]
fn every_kit_home_is_an_event() {
    use career::parts::kit::{self, Home};
    let Some(roots) = roots() else { return };
    let b = Book::read(&roots);
    for (_, k, p) in kit::pieces() {
        let Home::Event(id) = p.home else { continue };
        let e = b.event(id).unwrap_or_else(|| panic!("{}: {id}", k.name));
        assert!(Book::hall_of(e).is_some(), "{}: {id}", k.name);
        println!("{} {}: {}", k.name, p.word(), b.event_name(e));
    }
}

/// Every event of the halls won ten times with a car of each title: a part for sure on the first win where the hall says
/// so, each part one the car can have on, and how many and which grades come of it.
#[test]
#[ignore = "needs the installed OVols"]
fn every_event_gives_its_parts() {
    use career::parts::Grade;
    use career::parts::prize::Tier;
    use career::payout::Finish;
    use game::events::settle::{ToWin, settle};
    use game::garage::Garage;
    use game::garage::shop::Shop;
    use menu::events::{Hall, Model, Row, Tab};
    use std::collections::BTreeMap;
    let Some(roots) = roots() else { return };
    let b = Book::read(&roots);
    let shop = Shop::open(&roots).unwrap().engine_vendors(true);
    // by tier: wins, parts, Works ones, kit pieces
    let mut sums: BTreeMap<Tier, [u32; 4]> = BTreeMap::new();
    for (seed, car) in ["gt2-nr33n", "gt3-am0006", "gt4-cizt0001"].into_iter().enumerate() {
        let mut g = Garage::test(&[car]);
        g.events.seed = seed as u64 + 1;
        let offers = shop.can_win(&g.cars[0]).unwrap();
        for e in b.events.iter().filter(|e| Book::hall_of(e).is_some()) {
            let tier = Tier::of(e, &b.licenses);
            for n in 0..10u32 {
                let row = Row { id: e.id.clone(), ..Row::default() };
                let tab = Tab { rows: vec![row], ..Tab::default() };
                let mut m = Model { hall: Hall::League, tabs: vec![tab], ..Model::default() };
                b.add_parts(&mut m, &g);
                let said = m.tabs[0].rows[0].part.clone();
                let f = if e.races.len() > 1 { Finish::Series { standing: 1 } } else { Finish::Race { place: 1 } };
                let got = settle(&b, &mut g, e, f, &|_, _| None, Some(ToWin { offers: &offers, today: shop.today() })).unwrap();
                let sure = said.starts_with("First win") || said.starts_with("Every win");
                assert!(got.part.is_some() || !sure, "{} win {n}: {said}", e.id);
                assert!(n == 0 || !said.starts_with("First win"), "{} win {n}: {said}", e.id);
                let s = sums.entry(tier).or_default();
                s[0] += 1;
                let Some(w) = got.part else { continue };
                s[1] += 1;
                s[2] += u32::from(w.make.grade() == Grade::Works);
                s[3] += u32::from(w.make.kit.is_some());
                assert!(w.make.kit.is_some() || offers.contains(&(w.kind, w.stage)), "{car} {}: {w:?}", e.id);
            }
        }
        println!("{car}: {} parts", g.loose.len());
    }
    for (t, [wins, parts, works, kits]) in &sums {
        println!("{t:?}: {wins} wins, {parts} parts, {works} Works, {kits} of kits");
    }
}
