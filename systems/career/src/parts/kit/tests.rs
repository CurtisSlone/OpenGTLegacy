use super::super::{Grade, Totals, serial};
use super::*;

fn all_of(kit: u8, n: usize) -> Vec<(&'static str, Make)> {
    let all = pieces().filter(|(id, ..)| id.kit == kit).take(n);
    all.map(|(id, _, p)| (p.kind, id.make().unwrap())).collect()
}

fn totals(kit: u8, n: usize) -> Totals {
    Totals::of(all_of(kit, n).iter().map(|(k, m)| (*k, m)))
}

#[test]
fn kits_are_three_or_four_parts_of_their_brand() {
    let mut homes = std::collections::BTreeSet::new();
    for k in &KITS {
        assert!(matches!(k.pieces.len(), 3 | 4), "{}", k.name);
        assert_eq!(table::brand(k.brand).unwrap().grade, Grade::Works);
        let kinds: std::collections::BTreeSet<_> = k.pieces.iter().map(|p| p.kind).collect();
        assert_eq!(kinds.len(), k.pieces.len(), "{}: a part a kind", k.name);
        assert_eq!(k.pieces.iter().filter(|p| p.home == Home::Stock).count(), 1, "{}", k.name);
        for p in k.pieces {
            assert!(table::part_key(p.kind, p.stage).is_some(), "{} {}", p.kind, p.stage);
            let own = table::brand(k.brand).unwrap().family;
            let f = table::family(p.kind).unwrap();
            assert!(f == own || (f == table::Family::Tires && own == table::Family::Chassis), "{}", p.kind);
            if let Home::Event(e) = p.home {
                assert!(homes.insert(e), "{e} has two pieces");
                assert!(at_home(e).and_then(PieceId::piece) == Some(p));
            }
        }
        let at: Vec<u8> = k.bonuses.iter().map(|b| b.pieces).collect();
        assert_eq!(at, (2..=k.pieces.len() as u8).collect::<Vec<_>>(), "{}", k.name);
    }
    assert_eq!((homes.len(), pieces().count()), (15, 22));
}

#[test]
fn a_piece_s_serial_reads_back() {
    for (id, _, p) in pieces() {
        let s = serial(p.kind, p.stage, &id.make().unwrap()).unwrap();
        assert_eq!(serial::decode(&s), Ok((p.kind, p.stage, id.make().unwrap())), "{s}");
        assert_eq!(id.make().unwrap().grade(), Grade::Kit);
    }
    let halcyon = PieceId::named("CV", 1, 3).unwrap();
    assert!(serial("na_tune", 2, &halcyon.make().unwrap()).unwrap().starts_with("CV-NA2-K13-1-"));
    assert_eq!((PieceId::named("CV", 3, 1), PieceId::named("CV", 1, 5), PieceId::named("CV", 1, 0)), (None, None, None));
}

#[test]
fn bonuses_come_with_the_pieces_and_the_whole_kit_takes_the_costs_away() {
    // Halcyon: muffler, computer, NA tune, port polish
    assert_eq!((totals(0, 1).get(LowTorque), totals(0, 1).get(PeakPower)), (500, -200));
    assert_eq!(totals(0, 2).get(LowTorque), 500 - 300 + 200);
    assert_eq!((totals(0, 3).get(RevResponse), totals(0, 3).get(AllTorque)), (500, 0));
    let full = totals(0, 4);
    assert_eq!((full.get(PeakPower), full.get(LowTorque), full.get(AllTorque)), (1000, 1200, 300));
    assert_eq!((full.get(Weight), full.get(RevResponse)), (-4000, 1300));
    // Fjell's brake balance goes to the brakes' range
    let range = |n| totals(4, n).range(super::super::RangeOf::Brakes);
    assert_eq!((range(3), range(4)), (1000, 2000));
    // pieces of two kits do not count together
    let mixed: Vec<_> = all_of(0, 1).into_iter().chain(all_of(1, 2).into_iter().skip(1)).collect();
    let t = Totals::of(mixed.iter().map(|(k, m)| (*k, m)));
    assert_eq!((t.get(LowTorque), t.get(Spool)), (500, 0));
}

/// A whole kit stays inside the car's caps with room for a rolled part or two.
#[test]
fn a_whole_kit_s_power_is_inside_the_cap() {
    for k in 0..KITS.len() as u8 {
        let t = totals(k, 4);
        let power = t.get(PeakPower) + t.get(AllTorque) + t.get(Boost);
        assert!(power <= 1400 && t.get(TireGrip) <= 500 && t.get(Weight) >= -40_000, "{} {power}", KITS[usize::from(k)].name);
    }
}
