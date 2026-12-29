//! A maker's turbos and NA tunes are climbed stage by stage: a car takes
//! a maker's stage only with that maker's lower ones in the player's hands for it. GT2's own parts are outside it, and so
//! are the dealers' exclusives. Off with [`Shop::maker_stages`] off, as in the recordings from before it.

use career::parts::stock::{self, LADDER, Stocked};
use career::parts::{Family, Grade, Make, makers, oneoff, table, vendor};

use super::parts::{At, Part};
use super::shop::{DIRT, Refusal, Shop};
use super::{Garage, OwnedCar};

/// `1`, `1 and 2`, `1, 2 and 3`
pub fn stages_text(v: &[u8]) -> String {
    let s: Vec<String> = v.iter().map(u8::to_string).collect();
    match s.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => s.concat(),
    }
}

/// Who made `m` (None: an exclusive, which has no stages of its maker's).
fn maker(m: &Make) -> Option<&'static str> {
    (m.grade() != Grade::Exclusive).then(|| career::parts::brand(&m.brand)).flatten().map(|b| b.name)
}

/// A stage that has to be climbed to: its kind, its maker, and the stages under it that the car is offered.
struct Rung {
    kind: &'static str,
    maker: &'static str,
    lower: Vec<u8>,
}

/// What `p` is on car `c` (None: the rule does not ask for anything).
fn rung(shop: &Shop, c: &OwnedCar, p: &Part) -> Result<Option<Rung>, Refusal> {
    let kind = LADDER.into_iter().find(|k| *k == p.kind).filter(|_| shop.climbs());
    let Some((kind, maker)) = kind.zip(p.make.as_ref().and_then(maker)) else { return Ok(None) };
    let Some(o) = shop.offer_for(c, p)? else { return Ok(None) };
    let stage = o.item.stage();
    let of = shop.offers(&c.id)?;
    let lower = of.iter().filter(|o| o.item.kind().id == kind && o.item.stage() < stage).map(|o| o.item.stage());
    Ok(Some(Rung { kind, maker, lower: lower.collect() }))
}

/// The parts of car `c`'s own that are `stage` of `maker`'s `kind`.
fn own<'a>(c: &'a OwnedCar, kind: &'a str, maker: &'a str, stage: u8) -> impl Iterator<Item = &'a Part> {
    c.parts.iter().filter(move |p| is(p, kind, maker, stage))
}

fn is(p: &Part, kind: &str, who: &str, stage: u8) -> bool {
    p.kind == kind && p.stage == stage && p.make.as_ref().and_then(maker) == Some(who)
}

impl Garage {
    /// The stages of its maker that the part `p` needs before it goes on car `car`, or is sold to it.
    pub fn stages_missing(&self, shop: &Shop, car: usize, p: &Part) -> Result<Vec<u8>, Refusal> {
        let c = self.cars.get(car).ok_or(Refusal::NoCar)?;
        let Some(r) = rung(shop, c, p)? else { return Ok(Vec::new()) };
        let mut v = Vec::new();
        for s in r.lower {
            if self.stage_at(shop, car, r.kind, r.maker, s)?.is_none() {
                v.push(s);
            }
        }
        Ok(v)
    }

    /// [`Garage::stages_missing`] as a refusal.
    pub(super) fn climb_first(&self, shop: &Shop, car: usize, p: &Part) -> Result<(), Refusal> {
        let stages = self.stages_missing(shop, car, p)?;
        match p.make.as_ref().and_then(maker) {
            Some(m) if !stages.is_empty() => Err(Refusal::Stages { maker: m.into(), stages }),
            _ => Ok(()),
        }
    }

    /// The player's stage `stage` of `maker`'s `kind` for car `car`: the car's own, one on no car, or one left with another
    /// car that does not need it.
    pub(super) fn stage_at(&self, shop: &Shop, car: usize, kind: &str, maker: &str, stage: u8) -> Result<Option<u32>, Refusal> {
        if let Some(p) = own(&self.cars[car], kind, maker, stage).next() {
            return Ok(Some(p.id));
        }
        if let Some(p) = self.loose.iter().find(|p| is(p, kind, maker, stage)) {
            return Ok(Some(p.id));
        }
        for (k, c) in self.cars.iter().enumerate().filter(|(k, _)| *k != car) {
            for p in own(c, kind, maker, stage).filter(|p| !c.graded_on.contains(&p.id)) {
                if self.held_by(shop, At::Car(k), p)?.is_none() {
                    return Ok(Some(p.id));
                }
            }
        }
        Ok(None)
    }

    /// The part on its own car that needs the part `p` under it: a higher stage of the same maker, with every lower one
    /// the car's (a car from before the rule that never had them holds none).
    pub(super) fn held_by(&self, shop: &Shop, at: At, p: &Part) -> Result<Option<&Part>, Refusal> {
        let At::Car(k) = at else { return Ok(None) };
        let c = self.cars.get(k).ok_or(Refusal::NoCar)?;
        let Some(on) = c.graded_of(&p.kind).filter(|on| on.id != p.id) else { return Ok(None) };
        let Some(r) = rung(shop, c, on)? else { return Ok(None) };
        let needed = r.lower.contains(&p.stage) && is(p, r.kind, r.maker, p.stage);
        let whole = r.lower.iter().all(|s| own(c, r.kind, r.maker, *s).next().is_some());
        let only = own(c, r.kind, r.maker, p.stage).count() < 2;
        Ok((needed && whole && only).then_some(on))
    }

    /// [`Garage::held_by`] as a refusal.
    pub(super) fn not_held(&self, shop: &Shop, at: At, p: &Part) -> Result<(), Refusal> {
        match self.held_by(shop, at, p)? {
            Some(on) => Err(Refusal::Held(self.held_text(shop, at, on))),
            None => Ok(()),
        }
    }

    /// `Corvane stage 3`: the part `on` that needs a lower one, on the car at `at`.
    pub(super) fn held_text(&self, shop: &Shop, at: At, on: &Part) -> String {
        let stage = match at {
            At::Car(k) => self.cars.get(k).and_then(|c| shop.offer_for(c, on).ok().flatten()),
            At::Loose => None,
        };
        let stage = stage.map_or(on.stage, |o| o.item.stage());
        format!("{} stage {stage}", on.make.as_ref().and_then(maker).unwrap_or_default())
    }

    /// The part `p` has gone on car `car`: the lower stages it stands on are the car's from now on.
    pub(super) fn climbed(&mut self, shop: &Shop, car: usize, p: &Part) -> Result<(), Refusal> {
        let Some(r) = rung(shop, &self.cars[car], p)? else { return Ok(()) };
        for s in r.lower {
            if let Some(id) = self.stage_at(shop, car, r.kind, r.maker, s)? {
                self.bring(car, id);
            }
        }
        Ok(())
    }

    /// This period's one-off (None: there is none, or it was bought).
    pub fn one_off(&self) -> Option<Stocked> {
        let period = stock::period(self.progress.day);
        let open = self.one_off_bought != Some(period);
        open.then(|| oneoff::of_period(period, &|w: &str| self.events.draw64(w))).flatten()
    }

    /// The graded parts of GT2's kinds for [`Garage::stock_for`], without those bought from it and still owned. Of the two kinds
    /// that are climbed a maker comes with all its stages, and one the player has a stage of always sells those missing.
    pub(super) fn stock_of_gt2_kinds(&self, shop: &Shop, car: usize) -> Result<Vec<Stocked>, Refusal> {
        let mut v = self.stock();
        if shop.vendors() {
            // (a kit's piece keeps its own draw, and so do the other families)
            v.retain(|s| s.make.kit.is_some() || table::family(s.kind) != Some(Family::Engine));
            v.extend(self.vendors_stock(shop, car)?);
            if shop.makers() {
                self.makers_stock(&mut v, shop, car)?;
            }
            return Ok(v);
        }
        if !shop.climbs() {
            return Ok(v);
        }
        // (a kit's piece keeps its own draw)
        v.retain(|s| !LADDER.contains(&s.kind) || s.make.kit.is_some());
        let period = stock::period(self.progress.day);
        let draw = |w: &str| self.events.draw64(w);
        for kind in LADDER {
            let stages: Vec<u8> = table::rolling().filter(|(k, _)| *k == kind).map(|(_, s)| s).collect();
            for b in [Grade::Tuned, Grade::Works].into_iter().flat_map(|g| table::brands_of(kind, g, false)) {
                let mut has = Vec::new();
                for s in &stages {
                    has.push(self.stage_at(shop, car, kind, b.name, *s)?.is_some());
                }
                let here = stock::maker_in(period, kind, b, &draw);
                let known = has.contains(&true);
                for (&stage, &has) in stages.iter().zip(&has) {
                    if !(here || known && !has) {
                        continue;
                    }
                    // a stage the car is missing is never sold out: another one is made of it
                    let copies = if has { 1 } else { MOST };
                    let of = |n| stock::of_maker(period, kind, stage, b, n, &draw);
                    let found = (0..copies).filter_map(of).find(|s| !self.has_one(s));
                    v.extend(found);
                }
            }
        }
        Ok(v)
    }

    /// The engine's vendors' parts this period for car `car` ([`stock::vendors_in`]): a vendor in stock has every stage, and
    /// one whose stages are climbed and the player has one of always sells those missing.
    fn vendors_stock(&self, shop: &Shop, car: usize) -> Result<Vec<Stocked>, Refusal> {
        let period = stock::period(self.progress.day);
        let draw = |w: &str| self.events.draw64(w);
        let mut v = Vec::new();
        for (kind, stages) in table::kinds_in(Family::Engine) {
            let here = stock::vendors_in(period, kind, &draw);
            for b in vendor::vendors() {
                let mut has = Vec::new();
                for s in 1..=stages {
                    has.push(self.stage_at(shop, car, kind, b.name, s)?.is_some());
                }
                let sold = here.iter().any(|h| h.key == b.key);
                let known = shop.climbs() && LADDER.contains(&kind) && has.contains(&true);
                for (stage, has) in (1..).zip(has) {
                    if !(sold || known && !has) {
                        continue;
                    }
                    let copies = if has { 1 } else { MOST };
                    let of = |n| stock::of_vendor(period, kind, stage, b, n, &draw);
                    v.extend((0..copies).filter_map(of).find(|s| !self.has_one(s)));
                }
            }
        }
        Ok(v)
    }

    /// What the other parts' makers ([`makers`]) make of the stock `v`: the makers there were have the parts they had, with
    /// their house style, and the new ones theirs beside them. A stage the car is missing is never sold out.
    fn makers_stock(&self, v: &mut Vec<Stocked>, shop: &Shop, car: usize) -> Result<(), Refusal> {
        *v = std::mem::take(v).into_iter().map(makers::today).filter(|s| !self.has_one(s)).collect();
        let period = stock::period(self.progress.day);
        let draw = |w: &str| self.events.draw64(w);
        for (kind, stage) in makers::parts() {
            for b in makers::makers_in(period, kind, stage, &draw) {
                // (dirt tires wait beside their car for a rally: another car's are no spare)
                let has = if (kind, stage) == ("tires", DIRT) {
                    own(&self.cars[car], kind, b.name, stage).next().is_some() || self.loose.iter().any(|p| is(p, kind, b.name, stage))
                } else {
                    self.stage_at(shop, car, kind, b.name, stage)?.is_some()
                };
                let copies = if has { 1 } else { MOST };
                let of = |n| makers::of_maker(period, kind, stage, b, n, &draw);
                v.extend((0..copies).filter_map(of).find(|s| !self.has_one(s)));
            }
        }
        Ok(())
    }

    /// The player has the part `s`.
    pub(super) fn has_one(&self, s: &Stocked) -> bool {
        self.graded_parts().any(|(_, p, m)| p.kind == s.kind && p.stage == s.stage && *m == s.make)
    }
}

/// How many of one stage a maker makes in a period at most (each has its own roll; a garage does not hold as many cars
/// that share one).
pub(super) const MOST: u32 = 1000;
