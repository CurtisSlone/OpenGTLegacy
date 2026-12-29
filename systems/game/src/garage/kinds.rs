//! The kinds of part GT2 never sold ([`career::parts::kinds`]) on the garage's cars: what they do
//! to the race spec, what goes with what, GT Auto's stock of them and their settings. None has a row in GT2's tables: a
//! part is on a car when [`OwnedCar::graded_on`] has it, and all it does is in the car's [`Totals`], so taking it off leaves
//! the car exactly as it was.

use std::collections::BTreeMap;

use career::parts::kinds::{self, DIALS, Dial, NewKind};
use career::parts::stock::{self, Stocked};
use career::parts::{Effect, Make, Totals, makers};
use cardb::part_scales::ONE;
use cardb::race_spec::RaceSpec;
use cardb::settings::Setting;
use cardb::shop::kind_of;

use super::parts::{Part, cap};
use super::shop::{Refusal, Shop, Work};
use super::{Garage, OwnedCar};
use crate::events::known::Known;
use crate::mixed::data::Figures;
use crate::mixed::themes::Themes;

pub(super) const SUPERCHARGER: &str = "supercharger";
const FINAL_DRIVE: &str = "final_drive";

/// 100 mph: where the downforce of parts counts against the cap on grip.
const CAP_SPEED: f64 = 44.704;

/// Puts what these kinds do on a race spec, but for the ballast ([`ballast`]): all of it values both physics models read.
pub(super) fn put(spec: &mut RaceSpec, t: &Totals) {
    let up = |e| 1.0 + f64::from(t.get(e)) / 10_000.0;
    let q12 = |e| (up(e).max(0.25) * f64::from(ONE)).round() as i32;
    spec.part_scales.roll_axle = [q12(Effect::FrontRoll), q12(Effect::RearRoll)];
    if t.get(Effect::FinalDrive) != 0 {
        let f = f64::from(spec.gearbox.final_drive.0);
        spec.gearbox.final_drive.0 = (f * up(Effect::FinalDrive).clamp(0.5, 1.5)).round() as i32;
    }
    if t.get(Effect::WheelInertia) != 0 {
        for i in spec.drivetrain.wheel_inertia.iter_mut().filter(|i| **i != 0) {
            *i = (f64::from(*i) * up(Effect::WheelInertia).max(0.25)).round().clamp(1.0, 255.0) as u8;
        }
    }
    electronics(spec, t);
    let whole = |e| (f64::from(t.get(e)) / 100.0).round() as i32;
    for (v, e) in spec.body.downforce.iter_mut().zip([Effect::FrontDownforce, Effect::RearDownforce]) {
        v.0 = v.0.saturating_add(whole(e)).max(0);
    }
    if t.get(Effect::Drag) != 0 {
        // (a car keeps at least three quarters of its drag)
        let least = spec.body.drag.0 * 3 / 4;
        spec.body.drag.0 = spec.body.drag.0.saturating_add(whole(Effect::Drag)).max(least).max(1);
    }
}

/// The electronics' makers ([`career::parts::makers`]): "earlier" is a stability control that steps in at a smaller slide and a traction
/// control that lets less wheel spin in corners; the brakes' balance moves between the axles, and a yaw control moves more.
fn electronics(spec: &mut RaceSpec, t: &Totals) {
    let q12 = |v: f64| ((1.0 + v / 10_000.0).max(0.25) * f64::from(ONE)).round() as i32;
    let of = |e| f64::from(t.get(e));
    spec.part_scales.electronics = [
        q12(of(Effect::AscHard)),
        q12(-of(Effect::AscEarly)),
        q12(of(Effect::TcsEarly)),
        q12(of(Effect::TcsHard)),
        q12(of(Effect::YawForce)),
    ];
    let bias = of(Effect::BrakeBias) / 10_000.0;
    if bias != 0.0 {
        for (v, x) in spec.brakes.balance.iter_mut().zip([1.0 + bias, 1.0 - bias]) {
            *v = (f64::from(*v) * x).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// How much of the car's weight the downforce `added` (both ends, GT2's coefficient times 100) is at [`CAP_SPEED`].
fn pressed(spec: &RaceSpec, added: i32) -> f64 {
    let b = &spec.body;
    // (the physics' own frontal area and air: `spec_expand`)
    let area = f64::from(b.width.0) * 0.95 * f64::from(b.height.0) / 1e6;
    let newtons = area * 0.4 * f64::from(added) / 100.0 * CAP_SPEED * CAP_SPEED;
    newtons / (f64::from(b.weight.0.max(1)) * 9.81)
}

/// The grip parts give `spec` over `was` (the car without them): the tires' and the downforce's at [`CAP_SPEED`].
pub(super) fn grip_added(spec: &RaceSpec, was: &RaceSpec) -> f64 {
    let added: i32 = spec.body.downforce.iter().zip(&was.body.downforce).map(|(a, b)| a.0 - b.0).sum();
    f64::from(spec.tire_scales.grip) / f64::from(ONE) - 1.0 + pressed(was, added).max(0.0)
}

/// Keeps the parts' downforce to the room the tires leave under the cap on grip.
pub(super) fn downforce_inside(spec: &mut RaceSpec, was: &RaceSpec) {
    let over = grip_added(spec, was) - cap::GRIP;
    let added: i32 = spec.body.downforce.iter().zip(&was.body.downforce).map(|(a, b)| a.0 - b.0).sum();
    if over <= 0.0 || added <= 0 {
        return;
    }
    let keep = (1.0 - over / pressed(was, added)).max(0.0);
    for (a, b) in spec.body.downforce.iter_mut().zip(&was.body.downforce) {
        a.0 = b.0 + (f64::from(a.0 - b.0) * keep).floor() as i32;
    }
}

/// The ballast goes in last: it is weight put in on purpose, so it takes nothing from the cap on weight, and gives no room
/// under it.
pub(super) fn ballast(spec: &mut RaceSpec, t: &Totals) {
    let kg = f64::from(t.get(Effect::BallastWeight)) / 1000.0;
    if kg <= 0.0 {
        return;
    }
    let car = f64::from(spec.body.weight.0.max(1));
    let place = (f64::from(t.get(Effect::BallastPlace)) / 10_000.0).clamp(0.0, 1.0);
    let front = (f64::from(spec.body.front_weight.0) / 100.0 * car + place * kg) / (car + kg);
    spec.body.front_weight.0 = (front * 100.0).round() as i32;
    spec.body.weight.0 = (car + kg).round() as i32;
}

/// `kind`'s name at `stage`, as GT Auto's messages have it.
pub(super) fn stage_name(k: &NewKind, stage: u8) -> String {
    if k.stages() == 1 { k.name.into() } else { format!("{} stage {stage}", k.name) }
}

impl OwnedCar {
    /// What the settings of the new kinds' parts among `on` add.
    pub(super) fn dialed(&self, on: &[u32]) -> Vec<(Effect, i32)> {
        let mut v = Vec::new();
        for (id, steps) in self.dials.iter().filter(|(id, _)| on.contains(id)) {
            let Some(p) = self.parts.iter().find(|p| p.id == *id) else { continue };
            let Some(m) = &p.make else { continue };
            v.extend(kinds::dials_of(&p.kind).flat_map(|d| d.effects(m, steps[d.at.min(1)])));
        }
        v
    }

    /// The part of the new kind `kind` on the car with its settings.
    pub fn dials_on(&self, kind: &str) -> Option<(&Part, [i8; 2])> {
        let p = self.graded_of(kind)?;
        Some((p, self.dials.get(&p.id).copied().unwrap_or_default()))
    }

    /// Sets `d` to `step`, held to its ends. False: nothing changed.
    pub fn set_dial(&mut self, d: &Dial, step: i8) -> bool {
        let Some((id, mut all)) = self.dials_on(d.kind).map(|(p, s)| (p.id, s)) else { return false };
        let was = all[d.at.min(1)];
        all[d.at.min(1)] = step.clamp(d.range.0, d.range.1);
        if all == [0; 2] {
            self.dials.remove(&id);
        } else {
            self.dials.insert(id, all);
        }
        all[d.at.min(1)] != was
    }

    /// The settings of the parts on the car as `from` has them (those of a part that was not on then stay).
    pub(super) fn dials_back(&mut self, from: &BTreeMap<u32, [i8; 2]>, on: &[u32]) {
        for d in &DIALS {
            if let Some((p, _)) = self.dials_on(d.kind)
                && on.contains(&p.id)
            {
                let step = from.get(&p.id).map_or(0, |s| s[d.at.min(1)]);
                self.set_dial(d, step);
            }
        }
    }

    /// A part of the new kinds that counts as tuning is on (ballast is weight, as GT2's weight reduction is not tuning).
    pub fn tuned_with_kinds(&self) -> bool {
        kinds::KINDS.iter().any(|k| k.id != "ballast" && self.graded_of(k.id).is_some())
    }
}

impl Shop {
    /// With `on` GT Auto sells the kinds GT2 never sold ([`career::parts::kinds`]).
    pub fn part_kinds(mut self, on: bool) -> Shop {
        self.new_kinds = on;
        self
    }

    pub fn sells_kinds(&self) -> bool {
        self.new_kinds
    }

    /// With `on` the kinds that take an engine's revs down are among them ([`kinds::REVS`]).
    pub fn rev_parts(mut self, on: bool) -> Shop {
        self.rev_parts = on;
        self
    }

    /// GT Auto sells the new kind `kind`.
    pub fn sells_kind(&self, kind: &str) -> bool {
        self.new_kinds && (self.rev_parts || !kinds::REVS.contains(&kind))
    }

    /// A part's name for a message.
    pub fn part_name(&self, kind: &str, stage: u8) -> String {
        match (kinds::find(kind), cardb::shop::Item::of(kind, stage)) {
            (Some(k), _) => stage_name(k, stage),
            (None, Some(i)) => self.name(i),
            (None, None) => kind.replace('_', " "),
        }
    }

    /// What a Standard part would cost where `p` goes on car `c` (None: it does not go on it).
    pub fn price_under(&self, c: &OwnedCar, p: &Part) -> Result<Option<i64>, Refusal> {
        match kinds::find(&p.kind) {
            Some(k) => Ok(k.price_of(p.stage)),
            None => Ok(self.offer_for(c, p)?.map(|o| i64::from(o.price))),
        }
    }

    /// Why car `c` as it is cannot have a part of the new kind `kind` on.
    pub fn kind_barred(&self, c: &OwnedCar, kind: &str) -> Result<Option<Refusal>, Refusal> {
        let why = match kind {
            SUPERCHARGER if self.blown(c)? => "This car came with a turbo or a supercharger.",
            FINAL_DRIVE if self.own_final_drive(c, &self.work(c)?)? => {
                "The gearbox on the car sets its own final drive."
            }
            _ => return Ok(None),
        };
        Ok(Some(Refusal::Cannot(why.into())))
    }

    /// The car came with a turbo or a supercharger.
    fn blown(&self, c: &OwnedCar) -> Result<bool, Refusal> {
        if let Some(b) = self.blown.borrow().get(&c.id) {
            return Ok(*b);
        }
        let came = OwnedCar::stock(&c.id, c.came);
        let turbo = self.work_on(&came, None)?.tune.settings.turbo[0] != 0;
        let known = || -> Result<bool, Refusal> {
            let figures = Figures::shipped();
            let known = Known::of(&*self.record(&c.id)?, figures.cars.get(&c.id), Themes::shipped().of_car(&c.id));
            Ok(known.supercharger)
        };
        let blown = turbo || known()?;
        self.blown.borrow_mut().insert(c.id.clone(), blown);
        Ok(blown)
    }

    /// The gearbox of `w` has its ratios to set, the final drive among them.
    fn own_final_drive(&self, c: &OwnedCar, w: &Work) -> Result<bool, Refusal> {
        Ok(!w.rows(self, c)?.read(&w.tune, Setting::Gears)?.is_empty())
    }

    /// A part of the new kind `kind` can stay on car `c` when it is as `w` has it: a turbo kit takes the place of a
    /// supercharger, and a gearbox with a final drive to set that of a final drive.
    pub(super) fn kind_stays(&self, c: &OwnedCar, w: &Work, kind: &str) -> Result<bool, Refusal> {
        Ok(match kind {
            SUPERCHARGER => kind_of("turbo").map_or(Ok(0), |k| w.fitted(self, c, k))? == 0,
            FINAL_DRIVE => !self.own_final_drive(c, w)?,
            _ => true,
        })
    }

    /// Car `c` with the part `p` of a new kind on. A supercharger takes the turbo kit's place.
    pub(super) fn with_kind(&self, c: &OwnedCar, p: &Part) -> Result<Work, Refusal> {
        let mut car = c.clone();
        let mut same = true;
        if p.kind == SUPERCHARGER {
            for k in ["turbo", "intercooler"].into_iter().filter_map(kind_of) {
                if self.fitted(&car, k)?.is_some_and(|s| s > 0) {
                    let w = self.with(&car, k, 0)?.0;
                    car.put_on(&w, None);
                    same = false;
                }
            }
        }
        self.beside(&car, &p.kind, p.make.as_ref(), same)
    }

    /// Car `c` without its part of the new kind `kind`.
    pub(super) fn without_kind(&self, c: &OwnedCar, kind: &str) -> Result<Work, Refusal> {
        self.beside(c, kind, None, true)
    }

    fn beside(&self, c: &OwnedCar, kind: &str, make: Option<&Make>, same: bool) -> Result<Work, Refusal> {
        let mut w = self.work(c)?;
        let old = c.graded_of(kind).map(|p| p.id);
        // (what it takes the place of comes off too)
        let rival = make.and_then(|_| kinds::rival(kind)).and_then(|k| c.graded_of(k)).map(|p| p.id);
        w.others = c.graded_on.iter().copied().filter(|id| Some(*id) != old && Some(*id) != rival).collect();
        w.graded = c.totals_of(&w.others, make.map(|m| (kind, m)));
        w.same_setup = same;
        Ok(w)
    }
}

impl Garage {
    /// GT Auto's graded parts this period for car `car`, the new kinds' among them when it sells those: a Budget, Club or
    /// Tuned maker of every kind always, a Works one now and then. The one-off comes last, for this car or not.
    pub fn stock_for(&self, shop: &Shop, car: usize) -> Result<Vec<Stocked>, Refusal> {
        let mut v = self.stock_of_gt2_kinds(shop, car)?;
        if shop.sells_kinds() {
            self.add_new_kinds(&mut v, shop, car)?;
        }
        v.extend(self.one_off().filter(|_| shop.has_one_offs()));
        Ok(v)
    }

    fn add_new_kinds(&self, v: &mut Vec<Stocked>, shop: &Shop, car: usize) -> Result<(), Refusal> {
        let period = stock::period(self.progress.day);
        let draw = |w: &str| self.events.draw64(w);
        for k in kinds::KINDS.iter().filter(|k| shop.sells_kind(k.id)) {
            let mut here = kinds::makers_in(period, k.id, &draw);
            if shop.makers() {
                here.extend(makers::makers_in(period, k.id, 1, &draw));
            }
            for b in here {
                for stage in 1..=k.stages() {
                    let has = self.stage_at(shop, car, k.id, b.name, stage)?.is_some();
                    // a stage the car is missing is never sold out: another one is made of it
                    let copies = if has { 1 } else { super::ladder::MOST };
                    let of = |n| kinds::of_maker(period, k.id, stage, b, n, &draw);
                    v.extend((0..copies).filter_map(of).find(|s| !self.has_one(s)));
                }
            }
        }
        Ok(())
    }

    /// Takes the part of the new kind `kind` off car `car`; it stays the car's.
    pub fn take_off(&mut self, shop: &Shop, car: usize, kind: &str) -> Result<(), Refusal> {
        let c = self.cars.get(car).ok_or(Refusal::NoCar)?;
        if c.graded_of(kind).is_none() {
            let name = kinds::find(kind).map_or(kind, |k| k.name);
            return Err(Refusal::Cannot(format!("There is no {} on this car.", name.to_lowercase())));
        }
        let w = shop.without_kind(c, kind)?;
        self.cars[car].put_on(&w, None);
        Ok(())
    }
}
