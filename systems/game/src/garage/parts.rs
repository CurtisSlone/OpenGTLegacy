//! Owned parts: each part is an instance with its own id, kept on the car that
//! owns it (or loose in the garage). GT2 keeps one bit per shop item instead; that mask is only derived here
//! ([`OwnedCar::owned_bits`]), never kept beside the instances, so the two cannot disagree. Which parts are fitted
//! is the car's set-up block, not the instance: a set-up slot holds the row that is fitted.
//!
//! A graded part ([`career::parts`]) carries its make: brand and rolled modifiers. It fits the same row as the Standard
//! part of its kind and stage, so the row cannot say which one is on: [`OwnedCar::graded_on`] lists the graded ones
//! that are. Every change of a set-up's parts goes through [`Garage`]'s fits, which keep that list true.

use career::parts::prize::Won;
use career::parts::stock::{self, Stocked};
use career::parts::{Effect, Grade, Make, RangeOf, Totals};
use cardb::RaceSpec;
use cardb::engine::shown_power;
use cardb::part_scales::{ONE, PartScales, peak_power, scaled};
use cardb::settings::Ranges;
use cardb::shop::{ITEM_COUNT, Item};
use cardb::TireScales;

use super::{Garage, OwnedCar};

/// Where a part came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// An owned bit of a GT2 save (or of one of the game's saves from before parts were instances).
    Gt2Save,
    /// Bought in a shop.
    Shop,
    /// Won.
    Prize,
    /// A dealer's.
    Dealer,
    /// It came with the car (GT2's race cars have their tires).
    Car,
}

impl Origin {
    pub fn code(self) -> u8 {
        match self {
            Origin::Gt2Save => 0,
            Origin::Shop => 1,
            Origin::Prize => 2,
            Origin::Dealer => 3,
            Origin::Car => 4,
        }
    }

    pub fn of(code: u8) -> Option<Origin> {
        Some(match code {
            0 => Origin::Gt2Save,
            1 => Origin::Shop,
            2 => Origin::Prize,
            3 => Origin::Dealer,
            4 => Origin::Car,
            _ => return None,
        })
    }
}

/// One owned part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its number in this career, from 1, never used again ([`Garage::parts_made`]).
    pub id: u32,
    /// The part kind (a `PartKinds` id: `turbo`, `tires`).
    pub kind: String,
    /// The shop stage, from 1.
    pub stage: u8,
    /// The brand and the rolled modifiers of a graded part; None: Standard.
    pub make: Option<Make>,
    pub origin: Origin,
    /// Credits paid, when known (0: came for free).
    pub paid: Option<i64>,
}

impl Part {
    /// A Standard part of GT2's shop item `item`.
    pub fn standard(id: u32, item: Item, origin: Origin, paid: Option<i64>) -> Part {
        Part {
            id,
            kind: item.kind().id.to_string(),
            stage: item.stage(),
            make: None,
            origin,
            paid,
        }
    }

    /// A part of a kind and stage in nobody's garage (a page works out what it would do).
    pub(super) fn blank(kind: &str, stage: u8) -> Part {
        Part { id: 0, kind: kind.into(), stage, make: None, origin: Origin::Shop, paid: None }
    }

    /// The GT2 shop item it is, when it is a Standard part GT2 sells.
    pub fn item(&self) -> Option<Item> {
        self.base().filter(|_| self.make.is_none())
    }

    /// The shop item it goes on as, whatever its grade.
    pub fn base(&self) -> Option<Item> {
        Item::of(&self.kind, self.stage)
    }

    pub fn grade(&self) -> Grade {
        self.make.as_ref().map_or(Grade::Standard, Make::grade)
    }

    /// A kit's piece or an exclusive: named at one stage, it goes on a car that is not offered it as the nearest below.
    pub fn any_stage(&self) -> bool {
        matches!(self.grade(), Grade::Kit | Grade::Exclusive)
    }

    /// What it costs new where its shop item costs `item` credits.
    pub fn price(&self, item: i64) -> i64 {
        self.make.as_ref().map_or(item, |m| career::parts::price(item, m))
    }

    /// What it counts for when it is sold, where its shop item costs `item` credits: its price there, and never more
    /// than was paid for it (a part can move to a car whose parts cost more).
    pub fn worth(&self, item: i64) -> i64 {
        let here = self.price(item);
        self.paid.filter(|p| *p > 0).map_or(here, |p| here.min(p))
    }

    /// Its serial number (None: a Standard part has none).
    pub fn serial(&self) -> Option<String> {
        career::parts::serial(&self.kind, self.stage, self.make.as_ref()?)
    }
}

/// The items of a GT2 owned mask (the bits past GT2's 50 items name nothing and are dropped; GT2 never sets them).
fn items_of(bits: u64) -> impl Iterator<Item = Item> {
    (0..ITEM_COUNT)
        .filter(move |i| bits >> i & 1 != 0)
        .filter_map(Item::new)
}

/// The instances GT2's owned mask `bits` gives, numbered on from `made` (which moves on).
pub(super) fn from_bits(bits: u64, made: &mut u32) -> Vec<Part> {
    items_of(bits)
        .map(|i| {
            *made = made.saturating_add(1);
            Part::standard(*made, i, Origin::Gt2Save, None)
        })
        .collect()
}

impl OwnedCar {
    /// GT2's owned mask (bit n: shop item n) of the Standard parts on this car.
    pub fn owned_bits(&self) -> u64 {
        self.parts.iter().filter_map(Part::item).fold(0, |m, i| m | i.bit())
    }

    /// True when a part of `item`'s kind and stage is this car's, of any grade.
    pub fn owns(&self, item: Item) -> bool {
        self.parts
            .iter()
            .any(|p| p.kind == item.kind().id && p.stage == item.stage())
    }

    /// True when the Standard part `item` is this car's.
    pub fn owns_standard(&self, item: Item) -> bool {
        self.parts.iter().any(|p| p.item() == Some(item))
    }

    /// The highest Standard stage owned of `kind` (0: none): what a kind that stays on goes back to when a graded part
    /// comes off.
    pub fn best_standard(&self, kind: &str) -> u8 {
        self.parts.iter().filter(|p| p.kind == kind && p.make.is_none()).map(|p| p.stage).max().unwrap_or(0)
    }

    /// The graded part fitted of `kind`.
    pub fn graded_of(&self, kind: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.kind == kind && self.graded_on.contains(&p.id))
    }

    /// The modifiers of the graded parts on the car, added up.
    pub fn totals(&self) -> Totals {
        self.totals_of(&self.graded_on, None)
    }

    /// The modifiers of the car's graded parts `on`, and of a part of some kind that is not the car's yet.
    pub(super) fn totals_of(&self, on: &[u32], new: Option<(&str, &Make)>) -> Totals {
        let mine = self.parts.iter().filter(|p| on.contains(&p.id));
        let mut t = Totals::of(mine.filter_map(|p| Some((p.kind.as_str(), p.make.as_ref()?))).chain(new));
        t.add(self.dialed(on));
        t
    }
}

/// Where an owned part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Loose,
    /// With this car, on it or not.
    Car(usize),
}

impl Garage {
    /// GT Auto's graded parts this period, without those bought from it and still owned.
    pub fn stock(&self) -> Vec<Stocked> {
        let mut v = stock::stock(stock::period(self.progress.day), &|w| self.events.draw64(w));
        let owned = |s: &Stocked| {
            let same = |p: &Part| p.kind == s.kind && p.stage == s.stage && p.make.as_ref() == Some(&s.make);
            self.cars.iter().flat_map(|c| &c.parts).chain(&self.loose).any(same)
        };
        v.retain(|s| !owned(s));
        v
    }

    fn all_parts(&self) -> impl Iterator<Item = (At, &Part)> {
        let cars = self.cars.iter().enumerate().flat_map(|(k, c)| c.parts.iter().map(move |p| (At::Car(k), p)));
        self.loose.iter().map(|p| (At::Loose, p)).chain(cars)
    }

    /// The owned part `id` and where it is.
    pub fn part(&self, id: u32) -> Option<(At, &Part)> {
        self.all_parts().find(|(_, p)| p.id == id)
    }

    /// Every graded part owned, where it is, and its make.
    pub fn graded_parts(&self) -> impl Iterator<Item = (At, &Part, &Make)> {
        self.all_parts().filter_map(|(at, p)| Some((at, p, p.make.as_ref()?)))
    }

    /// Puts a part won into the garage, on no car.
    pub fn win_part(&mut self, won: &Won) -> Result<u32, String> {
        let id = self.next_part()?;
        let p = Part { id, make: Some(won.make.clone()), origin: Origin::Prize, ..Part::blank(won.kind, won.stage) };
        self.loose.push(p);
        Ok(id)
    }

    /// Takes the part `id` out of the garage (the caller has checked that it is on no car).
    pub(super) fn remove_part(&mut self, id: u32) -> Option<Part> {
        if let Some(i) = self.loose.iter().position(|p| p.id == id) {
            return Some(self.loose.remove(i));
        }
        for c in &mut self.cars {
            if let Some(i) = c.parts.iter().position(|p| p.id == id) {
                let p = c.parts.remove(i);
                c.value = c.value.map(|v| v.saturating_sub(p.paid.unwrap_or(0)).max(0));
                return Some(p);
            }
        }
        None
    }

    /// A new part's id.
    pub(super) fn next_part(&mut self) -> Result<u32, String> {
        self.parts_made = self
            .parts_made
            .checked_add(1)
            .ok_or("garage: no part numbers left")?;
        Ok(self.parts_made)
    }

    /// True when the instances say no more than the cars' owned masks do: exactly the parts [`from_bits`] makes of
    /// them, car by car. The save then holds the masks only (`file`), as it did before parts were instances.
    pub(super) fn parts_are_bits(&self) -> bool {
        let mut made = 0;
        self.loose.is_empty()
            && self.cars.iter().all(|c| c.parts == from_bits(c.owned_bits(), &mut made))
            && made == self.parts_made
    }
}

/// The most a car's graded parts give together over the same car with the Standard parts:
/// peak power, weight and tire grip, as shares.
pub mod cap {
    pub const POWER: f64 = 0.15;
    pub const WEIGHT: f64 = 0.08;
    pub const GRIP: f64 = 0.05;
}

/// How much wider the graded parts' `t` open the car's settings.
pub fn ranges(t: &Totals) -> Ranges {
    Ranges {
        suspension: t.range(RangeOf::Suspension),
        gears: t.range(RangeOf::Transmission),
        lsd: t.range(RangeOf::Lsd),
        brake_balance: t.range(RangeOf::Brakes),
    }
}

/// Puts the graded parts' modifiers `t` on a race spec, for both physics models, inside the
/// car's caps ([`cap`]). Nothing to add leaves the spec as it was.
pub fn fit(spec: &mut RaceSpec, t: &Totals) {
    if t.is_empty() {
        return;
    }
    let before = peak_power(spec);
    let was = spec.clone();
    let lightest = spec.body.weight.0 - (f64::from(spec.body.weight.0) * cap::WEIGHT).floor() as i32;
    put(spec, t);
    revs_inside(spec, before);
    spec.body.weight.0 = spec.body.weight.0.max(lightest);
    spec.tire_scales.grip = spec.tire_scales.grip.min(TireScales::from_factors(1.0 + cap::GRIP, 1.0, 1.0).grip);
    super::kinds::downforce_inside(spec, &was);
    super::kinds::ballast(spec, t);
    // too much power: less torque everywhere, so the curve keeps the shape the parts gave it
    if let Some((was, now)) = before.zip(peak_power(spec)) {
        let most = was * (1.0 + cap::POWER);
        if now > most {
            spec.part_scales.torque_all = scaled(spec.part_scales.torque_all, (most / now * f64::from(ONE)) as i32);
        }
    }
}

/// What the bonuses that work at some revs only add at most, as a share: the caps count them as if they always worked.
fn at_some_revs(s: &PartScales) -> f64 {
    s.torque_rev.iter().map(|t| (f64::from(*t) / f64::from(ONE) - 1.0).max(0.0)).sum()
}

/// Keeps the bonuses that work at some revs only to the room the others leave under the power cap (`was`: the car's own
/// power). What is past it then does nothing, and takes nothing from the others.
fn revs_inside(spec: &mut RaceSpec, was: Option<f64>) {
    let share = at_some_revs(&spec.part_scales);
    if share <= 0.0 {
        return;
    }
    let all = spec.part_scales.torque_rev;
    spec.part_scales.torque_rev = [ONE; 3];
    let Some((was, now)) = was.zip(peak_power(spec)) else { return spec.part_scales.torque_rev = all };
    let room = (was * (1.0 + cap::POWER) / now - 1.0).clamp(0.0, share) / share;
    spec.part_scales.torque_rev = all.map(|t| if t > ONE { ONE + (f64::from(t - ONE) * room) as i32 } else { t });
}

/// How much of the car's caps the modifiers `t` ask for on `spec` (the car without them): the largest of the three
/// shares. 1: a cap is reached, and what is past it does nothing.
pub fn cap_used(spec: &RaceSpec, t: &Totals) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    let mut s = spec.clone();
    put(&mut s, t);
    // (a bonus at some revs counts as if it always worked)
    let more = 1.0 + at_some_revs(&s.part_scales);
    s.part_scales.torque_rev = [ONE; 3];
    let power = peak_power(spec).zip(peak_power(&s)).map_or(0.0, |(was, now)| (now * more / was - 1.0) / cap::POWER);
    let kg = f64::from(spec.body.weight.0.max(1));
    let weight = (kg - f64::from(s.body.weight.0)) / kg / cap::WEIGHT;
    let grip = super::kinds::grip_added(&s, spec) / cap::GRIP;
    power.max(weight).max(grip).max(0.0)
}

/// The modifiers as they are, with no cap. Several parts may share an effect; the sums are kept to what the physics
/// can take.
fn put(spec: &mut RaceSpec, t: &Totals) {
    let hundredths = |e| f64::from(t.get(e)) / 10_000.0;
    let q12 = |v: f64| (v * f64::from(ONE)).round() as i32;
    // 1 + the sum, at least a quarter
    let scale = |e| q12((1.0 + hundredths(e)).max(0.25));
    // shares of the car's own speeds, read only when a part has one
    let share = |e, of: &dyn Fn() -> f64| match t.get(e) {
        0 => 0,
        v => (f64::from(v) / 10_000.0 * of()).round() as i32,
    };
    let band = share(Effect::BandShare, &|| f64::from(shown_power(spec).power_rpm));
    let revs = share(Effect::RevLimitShare, &|| f64::from(shown_power(spec).rev_limit));
    let spool = share(Effect::SpoolShare, &|| {
        spec.engine.turbo.stages.iter().map(|s| f64::from(s.rpm.0) * 100.0).fold(0.0, f64::max)
    });
    // (an engine keeps at least three fifths of its revs)
    let limiter = match t.get(Effect::Limiter) {
        0 => 0,
        v => v.max(-(shown_power(spec).rev_limit * 2 / 5)),
    };
    spec.fit_parts(
        PartScales {
            torque_low: scale(Effect::LowTorque),
            torque_high: scale(Effect::PeakPower),
            torque_all: scale(Effect::AllTorque),
            band_rpm: t.get(Effect::Band).saturating_add(band),
            rev_limit_rpm: t.get(Effect::RevLimit).saturating_add(revs).saturating_add(limiter),
            // (up, the box shifts where it did: past the power peak a later shift is slower)
            shift_rpm: limiter.min(0),
            // revs that rise x faster: an engine that much lighter to turn
            engine_inertia: q12(1.0 / (1.0 + hundredths(Effect::RevResponse)).max(0.25)),
            boost: scale(Effect::Boost),
            spool_rpm: t.get(Effect::Spool).saturating_add(spool),
            // boost that takes x less time: that much faster
            boost_rate: q12(1.0 / (1.0 + hundredths(Effect::Lag)).max(0.25)),
            shift_time: scale(Effect::ShiftTime),
            lsd_lock: scale(Effect::LsdLock),
            roll_stiffness: scale(Effect::RollStiffness),
            unsprung: scale(Effect::UnsprungWeight),
            cg_drop_um: -t.get(Effect::CenterOfGravity),
            torque_rev: [Effect::LowRevs, Effect::MiddleRevs, Effect::HighRevs].map(scale),
            // (a new kind's: `kinds::put`)
            roll_axle: [ONE; 2],
            electronics: [ONE; 5],
        },
        (f64::from(t.get(Effect::Weight)) / 1000.0).round() as i32,
    );
    let tire = |e| (1.0 + hundredths(e)).max(0.0);
    spec.tire_scales = TireScales::from_factors(tire(Effect::TireGrip), tire(Effect::TireWear), tire(Effect::WarmUp));
    super::kinds::put(spec, t);
}

#[cfg(test)]
mod tests;
