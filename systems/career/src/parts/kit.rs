//! The kits: named sets of a Works brand's parts, collected from several places. A piece is
//! not rolled: every copy of it is the same part, with a little less than a Works part's gains and one trade-off. The
//! pieces fitted together add set bonuses, and the whole kit takes the pieces' trade-offs away.

use super::Effect::{self, *};
use super::{Make, Modifier, table};

/// Where a piece comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    /// GT Auto's stock, now and then.
    Stock,
    /// The first win of this event (its content ID).
    Event(&'static str),
    /// A 0-400 m run in GT Auto's Machine Test in this time (ms) or less, once.
    Run400(u32),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Piece {
    /// The part it is, as a Standard one's kind and stage.
    pub kind: &'static str,
    pub stage: u8,
    pub home: Home,
    pub gains: &'static [(Effect, i32)],
    pub cost: (Effect, i32),
}

impl Piece {
    /// What it is, in a word or two (`NA tune`).
    pub fn word(&self) -> &'static str {
        match self.kind {
            "na_tune" => "NA tune",
            "port_polish" => "port polish",
            "lsd" => "LSD",
            "weight_reduction" => "weight reduction",
            kind => kind,
        }
    }
}

/// What `pieces` of a kit on one car add: the part kind a setting range belongs to (else empty), effect, amount.
#[derive(Debug, PartialEq, Eq)]
pub struct Bonus {
    pub pieces: u8,
    pub effects: &'static [(&'static str, Effect, i32)],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Kit {
    /// The Works brand that makes it, and its number there (serials).
    pub brand: &'static str,
    pub number: u8,
    pub name: &'static str,
    pub about: &'static str,
    pub pieces: &'static [Piece],
    /// By the pieces they take; the last one takes all.
    pub bonuses: &'static [Bonus],
}

/// A piece of a kit: its places in [`KITS`] and [`Kit::pieces`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PieceId {
    pub kit: u8,
    pub piece: u8,
}

const fn p(
    kind: &'static str,
    stage: u8,
    home: Home,
    gains: &'static [(Effect, i32)],
    cost: (Effect, i32),
) -> Piece {
    Piece { kind, stage, home, gains, cost }
}

const fn b(pieces: u8, effects: &'static [(&'static str, Effect, i32)]) -> Bonus {
    Bonus { pieces, effects }
}

use Home::{Event, Run400, Stock};

/// The six kits, two a Works brand, each kit and piece at its place for good (saves and serials name them by it). Percent in hundredths, weight in grams, heights in micrometers.
pub const KITS: [Kit; 6] = [
    Kit {
        brand: "CV",
        number: 1,
        name: "Halcyon",
        about: "A strong, wide power band without a turbo",
        pieces: &[
            p("muffler", 2, Event("gt2-event-htc0003"), &[(LowTorque, 500), (Weight, -4000)], (PeakPower, -200)),
            p("computer", 1, Event("gt2-event-psc0003"), &[(PeakPower, 300), (RevLimit, 350)], (LowTorque, -300)),
            p("na_tune", 2, Event("gt2-event-tcn0003"), &[(PeakPower, 400), (LowTorque, 500)], (Weight, 3000)),
            p("port_polish", 1, Stock, &[(PeakPower, 300), (RevResponse, 800)], (LowTorque, -300)),
        ],
        bonuses: &[b(2, &[("", LowTorque, 200)]), b(3, &[("", RevResponse, 500)]), b(4, &[("", AllTorque, 300)])],
    },
    Kit {
        brand: "CV",
        number: 2,
        name: "Tempest",
        about: "Early, steady boost",
        pieces: &[
            p("muffler", 2, Event("gt2-event-4wd0002"), &[(Spool, -300), (Weight, -3000)], (PeakPower, -200)),
            p("intercooler", 1, Event("gt2-event-80s0005"), &[(Lag, -1000), (PeakPower, 300)], (Weight, 3000)),
            p("turbo", 2, Event("gt2-event-tct0003"), &[(Boost, 650), (Spool, -400)], (Lag, 800)),
            p("computer", 1, Stock, &[(PeakPower, 300), (RevLimit, 300)], (LowTorque, -300)),
        ],
        bonuses: &[
            b(2, &[("", Spool, -150)]),
            b(3, &[("", LowTorque, 300)]),
            b(4, &[("", Lag, -1500), ("", PeakPower, 150)]),
        ],
    },
    Kit {
        brand: "CD",
        number: 1,
        name: "Quarter Mile",
        about: "Quick shifts and quick revs",
        pieces: &[
            // (stock, a Skyline GT-R needs 13.5 s and more)
            p("flywheel", 3, Run400(12_000), &[(RevResponse, 900), (AllTorque, 200)], (Weight, 2000)),
            p("clutch", 3, Event("gt2-event-msc0003"), &[(ShiftTime, -1500), (RevResponse, 600)], (AllTorque, -100)),
            p("transmission", 2, Stock, &[(ShiftTime, -1200), (AllTorque, 250)], (Weight, 4000)),
        ],
        bonuses: &[b(2, &[("", RevResponse, 500)]), b(3, &[("", ShiftTime, -1500), ("", AllTorque, 200)])],
    },
    Kit {
        brand: "CD",
        number: 2,
        name: "Long Haul",
        about: "Smooth power to the wheels over a long race",
        pieces: &[
            p("clutch", 2, Event("gt2-event-etm0001"), &[(AllTorque, 200), (ShiftTime, -800)], (RevResponse, -500)),
            p("lsd", 2, Event("gt2-event-est0001"), &[(LsdLock, 1250), (AllTorque, 150)], (Weight, 2000)),
            p("transmission", 3, Event("gt2-event-erm0001"), &[(SettingRange, 1250), (ShiftTime, -1000)], (Weight, 4000)),
            p("driveshaft", 1, Stock, &[(AllTorque, 200), (Weight, -4000)], (RevResponse, -300)),
        ],
        bonuses: &[b(2, &[("", Weight, -3000)]), b(3, &[("", RevResponse, 600)]), b(4, &[("", AllTorque, 250)])],
    },
    Kit {
        brand: "BD",
        number: 1,
        name: "Fjell",
        about: "Turn-in and braking on tarmac",
        pieces: &[
            p("brakes", 1, Event("gt2-event-stt0001"), &[(BrakeBalanceRange, 1000), (UnsprungWeight, -700)], (Weight, 3000)),
            p("suspension", 2, Event("gt2-event-gt305"), &[(RollStiffness, 750), (CenterOfGravity, -6000)], (UnsprungWeight, 400)),
            p("weight_reduction", 2, Event("gt2-event-gt505"), &[(Weight, -22500), (CenterOfGravity, -3000)], (RollStiffness, -400)),
            p("tires", 4, Stock, &[(TireGrip, 150), (WarmUp, -3500)], (TireWear, 1500)),
        ],
        bonuses: &[
            b(2, &[("", RollStiffness, 300)]),
            b(3, &[("", CenterOfGravity, -3000)]),
            b(4, &[("", TireGrip, 150), ("brakes", BrakeBalanceRange, 1000)]),
        ],
    },
    Kit {
        brand: "BD",
        number: 2,
        name: "Grus",
        about: "Grip and a steady car on dirt",
        pieces: &[
            p("brakes", 1, Event("gt2-event-dot0003"), &[(BrakeBalanceRange, 800), (UnsprungWeight, -700)], (Weight, 2000)),
            p("suspension", 2, Event("gt2-event-doc0001"), &[(SettingRange, 1500), (UnsprungWeight, -800)], (Weight, 4000)),
            p("tires", 7, Stock, &[(TireGrip, 300)], (WarmUp, 2000)),
        ],
        bonuses: &[b(2, &[("", RollStiffness, 400)]), b(3, &[("", TireGrip, 150), ("", CenterOfGravity, -5000)])],
    },
];

/// The keys of a piece's two modifiers: what it gains and what it costs.
const GAINS: char = '+';
pub(super) const COST: char = '-';

impl PieceId {
    pub fn kit(self) -> Option<&'static Kit> {
        KITS.get(usize::from(self.kit))
    }

    pub fn piece(self) -> Option<&'static Piece> {
        self.kit()?.pieces.get(usize::from(self.piece))
    }

    /// The part it is (None: no such piece).
    pub fn make(self) -> Option<Make> {
        let (k, p) = (self.kit()?, self.piece()?);
        let m = |key, effects| Modifier { key, step: 0, effects };
        Some(Make {
            brand: k.brand.to_string(),
            generation: table::GENERATION,
            mods: vec![m(GAINS, p.gains.to_vec()), m(COST, vec![p.cost])],
            kit: Some(self),
            one_off: None,
        })
    }

    /// The piece of `brand`'s kit `number` with this place from 1, as serials name them.
    pub fn named(brand: &str, number: u8, piece: u8) -> Option<PieceId> {
        let kit = KITS.iter().position(|k| k.brand == brand && k.number == number)? as u8;
        let id = PieceId { kit, piece: piece.checked_sub(1)? };
        id.piece().map(|_| id)
    }

    /// How a save of events names it as given.
    pub fn word(self) -> String {
        format!("part:kit {} {}", self.kit, self.piece)
    }
}

/// Every piece of every kit.
pub fn pieces() -> impl Iterator<Item = (PieceId, &'static Kit, &'static Piece)> {
    KITS.iter().zip(0u8..).flat_map(|(k, kit)| k.pieces.iter().zip(0u8..).map(move |(p, piece)| (PieceId { kit, piece }, k, p)))
}

/// The piece whose home is `event`.
pub fn at_home(event: &str) -> Option<PieceId> {
    pieces().find(|(_, _, p)| matches!(p.home, Home::Event(e) if e == event)).map(|(id, ..)| id)
}

/// The piece a 0-400 m run gives, with the time (ms) it asks for.
pub fn of_run400() -> Option<(PieceId, u32)> {
    pieces().find_map(|(id, _, p)| match p.home {
        Home::Run400(ms) => Some((id, ms)),
        _ => None,
    })
}

/// How many pieces of kit `kit` are among the fitted `makes` (a car has one part a kind, so no piece twice).
pub fn count<'a>(kit: u8, makes: impl Iterator<Item = &'a Make>) -> u8 {
    makes.filter(|m| m.kit.is_some_and(|id| id.kit == kit)).count() as u8
}

#[cfg(test)]
mod tests;
