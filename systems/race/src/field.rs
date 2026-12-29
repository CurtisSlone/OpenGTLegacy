//! The opponent field: GT2's opponent draw and its seeds, Arcade's difficulty level, and what
//! a race's field is built from (another title's race, a rally's ghost car), on OVol's `Gt2Classic` records (the
//! opponent records, the car colors, the pick tables' color letters). The profile builds the drawn cars as entries
//! (the Classic profile's `field`: the opponents' set-ups and the race builders).
//!
//! The draw is `classic_core::rng::pick_opponent` over a `FieldSource` built here. The car search answers entry 0
//! for a car it lacks, as GT2's does.

use classic_core::rng::{self, CarColor, ClassicRng, DrawSource, EventCar, FieldSource, Taken};
use ovol::models::records::gt2_classic as rec;
use ovol::models::records::gt2_rows::CarRows;

/// The disc region whose hidden flag applies: the US (the save's language byte 1).
pub const REGION_US: u8 = 1;

/// What the pick reads besides the event: the opponent records, the car colors and the color letters.
pub struct Catalog<'a> {
    pub opponents: &'a [rec::OpponentCar],
    pub colors: &'a [rec::CarColors],
    pub letters: &'a [u8],
    pub region: u8,
}

impl Catalog<'_> {
    /// The car of a 1-based opponent entry (0 when there is none, as GT2 reads a cleared record).
    pub fn car(&self, entry: u16) -> u32 {
        usize::from(entry)
            .checked_sub(1)
            .and_then(|k| self.opponents.get(k))
            .map_or(0, |o| o.car)
    }

    /// `80060934`: the car's colors entry (GT2's search answers entry 0 for a car it lacks).
    fn entry(&self, car: u32) -> Option<&rec::CarColors> {
        match self.colors.binary_search_by_key(&car, |c| c.car) {
            Ok(i) => self.colors.get(i),
            Err(_) => self.colors.first(),
        }
    }

    /// `80060A80`: sold in the region (language 0 asks bit 0, 1 bit 1, 2 bit 3, others bit 2; a set bit hides).
    pub fn usable(&self, car: u32) -> bool {
        let bit = match self.region {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => 2,
        };
        self.entry(car).is_some_and(|c| (c.hidden >> bit) & 1 == 0)
    }

    /// The car's colors in list order.
    pub fn colors(&self, car: u32) -> Vec<CarColor> {
        self.entry(car)
            .map(|c| {
                c.letters
                    .iter()
                    .zip(&c.swatches)
                    .map(|(&code, &rgb15)| CarColor { code, rgb15 })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `80060C38`: the color a letter names (the RGB of the car's color with that letter, case-insensitive; the first
    /// color's when none has it).
    pub fn color_by_letter(&self, car: u32, letter: u8) -> CarColor {
        let cs = self.colors(car);
        let rgb = cs
            .iter()
            .find(|c| c.code.eq_ignore_ascii_case(&letter))
            .or(cs.first())
            .map_or(0, |c| c.rgb15);
        CarColor {
            code: letter,
            rgb15: rgb,
        }
    }

    /// The letter a color spec names.
    pub fn letter(&self, spec: u8) -> u8 {
        self.letters.get(usize::from(spec)).copied().unwrap_or(0)
    }
}

struct Field<'a> {
    rng: ClassicRng,
    listed: &'a [rec::EventCarWord],
    cat: &'a Catalog<'a>,
    colors: Vec<CarColor>,
}

impl DrawSource for Field<'_> {
    fn draw(&mut self) -> u32 {
        self.rng.next_draw()
    }
}

impl FieldSource for Field<'_> {
    fn entry_count(&mut self) -> u32 {
        self.listed.len().min(16) as u32
    }
    fn entry(&mut self, k: u32) -> EventCar {
        self.listed.get(k as usize).map_or(
            EventCar {
                entry: 0,
                color_spec: 0,
            },
            |w| EventCar {
                entry: w.entry as u16,
                color_spec: w.color_spec,
            },
        )
    }
    fn car(&mut self, entry: u16) -> u32 {
        self.cat.car(entry)
    }
    fn usable(&mut self, car: u32) -> bool {
        self.cat.usable(car)
    }
    fn color_count(&mut self, car: u32) -> u32 {
        self.colors = self.cat.colors(car);
        self.colors.len() as u32
    }
    fn color(&mut self, _car: u32, i: u32) -> CarColor {
        self.colors.get(i as usize).copied().unwrap_or_default()
    }
    fn fixed_color(&mut self, car: u32, spec: u8) -> CarColor {
        self.cat.color_by_letter(car, self.cat.letter(spec))
    }
}

/// One opponent pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    /// The listed car (1-based opponent record).
    pub entry: u16,
    /// The record's car (the one the repeat check compares).
    pub car: u32,
    /// The car raced (the racing-modified body when the record's racing part has a stage).
    pub body: u32,
    /// The color letter code.
    pub color: u8,
}

/// The opponent field: `slots` picks from the event's list in GT2's order, each checked against the earlier picks
/// (`taken0` first), on a stream seeded with `seed`. `parts`: the database the
/// records' racing parts index (the body swap).
pub fn draw_field(
    cat: &Catalog<'_>,
    parts: &CarRows,
    listed: &[rec::EventCarWord],
    taken0: &[Taken],
    slots: usize,
    seed: u32,
) -> Vec<Pick> {
    // GT2 redraws an unusable car with no limit: a list with no car sold here would hang it; draw nothing instead
    if !listed.is_empty() && !listed.iter().take(16).any(|c| cat.usable(cat.car(c.entry as u16))) {
        return Vec::new();
    }
    let mut f = Field {
        rng: ClassicRng::new(seed),
        listed,
        cat,
        colors: Vec::new(),
    };
    let mut taken = taken0.to_vec();
    let mut picks = Vec::new();
    for _ in 0..slots {
        let Some(o) = rng::pick_opponent(&mut f, &taken) else {
            break;
        };
        taken.push(Taken {
            entry: o.entry,
            car: o.car,
        });
        let mut pick = Pick {
            entry: o.entry,
            car: o.car,
            body: o.car,
            color: o.color.code,
        };
        let rm = usize::from(o.entry)
            .checked_sub(1)
            .and_then(|k| cat.opponents.get(k))
            .map_or(0, racing_modify);
        if let Some(p) = parts.racing_modify.get(usize::from(rm)).filter(|p| p.stage != 0) {
            pick.body = p.body_id as u32;
            pick.color = rng::replacement_color(&mut f, pick.body, o.color_spec).code;
        }
        picks.push(pick);
    }
    picks
}

/// An opponent record's racing modification part (its sixth stored part: the record keeps brake, brake controller,
/// steer, chassis, lightweight, racing modification, ...), an index into the database's racing modification rows.
pub fn racing_modify(o: &rec::OpponentCar) -> u16 {
    o.parts[5]
}

/// The next field seed after `seed`: GT2's generator seeded with it, one draw (G6: the Arcade's seed after a race or
/// a reroll; GT2 itself seeds from its field count).
pub fn next_seed(seed: u32) -> u32 {
    ClassicRng::new(seed).next_draw()
}

/// A difficulty of Arcade's road race (the event row and the course flag a win sets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Level {
    Easy,
    #[default]
    Normal,
    Difficult,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Easy => "Easy",
            Level::Normal => "Normal",
            Level::Difficult => "Difficult",
        }
    }
}

/// What another title's record says of its race (the Classic profile's `ClassicData::title_race`).
#[derive(Clone, Copy, Debug)]
pub struct TitleRace<'a> {
    /// The event's content ID.
    pub id: &'a str,
    /// The GT Mode event whose AI bytes it is driven on.
    pub like: &'a str,
    pub laps: u8,
    /// By the clock, so many minutes (the build's `minutes`); `laps` is then not read.
    pub minutes: Option<u16>,
    /// The cars on the grid, the player's among them.
    pub cars: u8,
    /// 0: a standing start.
    pub start_speed_kmh: u8,
    /// Tire wear as `like` has it (GT2's endurance events); else none.
    pub tire_wear: bool,
}

/// The car of a rally's ghost as its file names it: its code, grid place, color's letter and transmission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostCar {
    pub car: u32,
    pub grid: u8,
    pub color: u8,
    pub transmission: u8,
}
