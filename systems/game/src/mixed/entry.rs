//! A pool car as a race entry: a GT2 car on GT2's stock set-up, another title's car as the presenter fits it to GT2
//! (its stock set-up on its own rows), driven by GT2's AI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use cardb::fit::Fitter;
use cardb::ids::CarId;
use cardb::shop::{DIRT_TIRES, ShopKind, kind_of};
use cardb::{build, engine, own, setup};
use cardb::tune::{PartKind, Tune};
use engine_core::units::whole_hp;
use profile_classic::load::{ClassicData, EntryCar, RaceOptions};
use profile_classic::resources::DriverKind;

use super::Rival;
use super::data::PoolCar;
use crate::garage::OwnedCar;
use crate::garage::shop::Shop;
use crate::race::{Entrant, FieldCar};

/// A car's figures on the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raced {
    /// Its peak power with its parts on, W.
    pub power_w: f64,
    pub kg: i32,
    pub turbo: bool,
}

impl Raced {
    /// Its power in whole hp, as it is shown and as an event's limit compares it.
    pub fn hp(&self) -> i64 {
        whole_hp(self.power_w)
    }
}

/// A car built for the race, and what its drawing needs.
#[derive(Clone, Debug)]
pub struct Built {
    pub entry: EntryCar,
    pub raced: Raced,
    /// Where an imported car's drawn body sits on GT2's wheels.
    pub seat: Option<vehicle::seat::Seat>,
    /// A GT2 car's wheel word.
    pub wheel: Option<u32>,
}

/// What an opponent is on: its stock tires, or the dirt tires GT Auto sells, for dirt and snow (GT2's ground is one
/// for both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tires {
    #[default]
    Stock,
    Dirt,
}

fn tires() -> Result<&'static ShopKind, String> {
    kind_of("tires").ok_or_else(|| "no tires in GT2's parts".to_string())
}

/// Puts the cars of a drawn field on their places of race `b` (car 1 on, where GT2's own picks stand) and on the
/// race's list `rivals`, on `tires`; what each one's drawing loads, by car. A car that is not installed is an error
/// with its name.
pub fn take_places(
    maker: &Maker<'_>,
    field: &[Rival],
    b: &mut profile_classic::load::RaceBuild,
    rivals: &mut [Entrant],
    options: RaceOptions,
    tires: Tires,
) -> Result<Vec<(usize, FieldCar)>, String> {
    if field.len() + 1 != b.entries.len() || field.len() + 1 != rivals.len() {
        return Err(format!("a field of {} cars for a race of {}", field.len(), b.entries.len().saturating_sub(1)));
    }
    let mut drawn = Vec::new();
    for (k, r) in field.iter().enumerate() {
        let Rival::Car { id, paint, parts } = r else { continue };
        let (e, rival) = (&mut b.entries[k + 1], &mut rivals[k + 1]);
        let grid = e.grid.unwrap_or(0);
        let (built, root) = if parts.is_empty() {
            maker.build_on(id, grid, options, tires)?
        } else {
            let root = maker.root_of(id)?;
            (maker.of_garage(&root, &super::kit::owned(maker.shop()?, id, parts)?, grid, options)?, root)
        };
        let (sound_variant, turbo) = (built.entry.sound, built.raced.turbo);
        *e = built.entry;
        let variant = menu::paint::variant(&*Ovol::shared(&root).map_err(|e| e.to_string())?, id, *paint);
        let code = id.strip_prefix("gt2-").map(|c| c.split_once('~').map_or(c, |(c, _)| c));
        let car = code.and_then(CarId::from_code).map_or(0, |c| c.0);
        let colors = maker.data.car_colors.as_deref().and_then(|cs| cs.iter().find(|c| c.car == car));
        let color = colors.and_then(|c| c.letters.get(variant as usize)).copied().unwrap_or(0);
        *rival = Entrant { car, id: Some(id.clone()), color, variant };
        let (seat, wheel) = (built.seat, built.wheel);
        drawn.push((k + 1, FieldCar { id: id.clone(), variant, root, seat, wheel, sound_variant, turbo }));
    }
    Ok(drawn)
}

/// Builds entries on one set of GT2's data.
pub struct Maker<'a> {
    roots: &'a [PathBuf],
    data: &'a ClassicData,
    presenter: vehicle::Presenter<'a>,
    raced: HashMap<(String, Tires), Option<Raced>>,
    /// GT Auto, opened for the first car with parts ([`super::kit`]).
    shop: std::cell::OnceCell<Shop>,
}

impl<'a> Maker<'a> {
    /// `gt2`: the volume `data` was read from.
    pub fn new(roots: &'a [PathBuf], gt2: &'a Ovol, data: &'a ClassicData) -> Result<Maker<'a>, String> {
        Ok(Maker { roots, data, presenter: vehicle::Presenter::new(gt2)?, raced: HashMap::new(), shop: Default::default() })
    }

    /// The parts shop as a new career has it.
    pub fn shop(&self) -> Result<&Shop, String> {
        if let Some(s) = self.shop.get() {
            return Ok(s);
        }
        let s = Shop::open(self.roots)?.maker_stages(false).engine_vendors(true).part_makers(true);
        Ok(self.shop.get_or_init(|| s))
    }

    /// The car as raced (None: it cannot race; said once in the log).
    pub fn raced(&mut self, c: &PoolCar) -> Option<Raced> {
        self.raced_on(c, Tires::Stock)
    }

    /// [`Maker::raced`] on `tires` (None as well: the car has none of them).
    pub fn raced_on(&mut self, c: &PoolCar, tires: Tires) -> Option<Raced> {
        let key = (c.id.clone(), tires);
        if let Some(r) = self.raced.get(&key) {
            return *r;
        }
        let r = match self.build_in(&c.root, &c.id, 0, RaceOptions::default(), tires) {
            Ok(b) => Some(b.raced),
            Err(e) => {
                crate::race::log(&format!("mixed fields: {e}"));
                None
            }
        };
        self.raced.insert(key, r);
        r
    }

    /// Whether car `id` is installed and can race on `tires` (said once in the log when it cannot).
    pub fn races(&mut self, id: &str, tires: Tires) -> bool {
        let key = (id.to_string(), tires);
        if let Some(r) = self.raced.get(&key) {
            return r.is_some();
        }
        let r = self.build_on(id, 0, RaceOptions::default(), tires).map(|(b, _)| b.raced);
        let r = r.map_err(|e| crate::race::log(&format!("mixed fields: {e}"))).ok();
        self.raced.insert(key, r);
        r.is_some()
    }

    /// Car `id` at grid place `grid`, wherever it is installed, and its root. An error names the car.
    pub fn build(&self, id: &str, grid: u8, options: RaceOptions) -> Result<(Built, PathBuf), String> {
        self.build_on(id, grid, options, Tires::Stock)
    }

    /// [`Maker::build`] on `tires`.
    pub fn build_on(&self, id: &str, grid: u8, options: RaceOptions, tires: Tires) -> Result<(Built, PathBuf), String> {
        let root = self.root_of(id)?;
        Ok((self.build_in(&root, id, grid, options, tires)?, root))
    }

    /// Where car `id` is installed.
    fn root_of(&self, id: &str) -> Result<PathBuf, String> {
        let r = crate::race::root_with(self.roots, id, Kind::Car);
        r.map(|r| r.0).ok_or_else(|| format!("{id}, a car of this race's field, is not installed"))
    }

    /// Garage car `c` of the install `root` as an opponent: built as it is for the player's own race ([`crate::race::build_car`]), its
    /// parts' bonuses inside the same caps.
    pub fn of_garage(&self, root: &Path, c: &OwnedCar, grid: u8, options: RaceOptions) -> Result<Built, String> {
        let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", c.id);
        let Some(setup) = &c.setup else { return self.build_in(root, &c.id, grid, options, Tires::Stock) };
        let (tune, totals, d) = (setup::decode(setup), c.totals(), self.data);
        let (race, turbo, seat, wheel) = match c.gt2_code() {
            Some(code) => {
                let b = d.free_drive_tuned(code, code, &tune, "", options, 0).map_err(|e| bad(&e.0))?;
                (b, tune.settings.turbo[0] != 0, None, Some(tune.wheel))
            }
            None => {
                let o = Ovol::shared(root).map_err(|e| bad(&e))?;
                let key = Key { id: c.id.clone(), kind: Kind::Car.tag(), sub: 0 };
                let rec = o.read_record::<Car>(&key).ok_or_else(|| bad(&"no car record"))?.map_err(|e| bad(&e))?;
                let ranges = crate::garage::parts::ranges(&totals);
                let (p, t) = own::present(&self.presenter, &rec, &d.cars, &d.gear_fill, &tune, None, ranges).map_err(|e| bad(&e))?;
                let b = d.free_drive_own(&p, &t, "", options, 0).map_err(|e| bad(&e.0))?;
                (b, t.settings.turbo[0] != 0, crate::race::seat_of(&c.id, &rec, &p), None)
            }
        };
        let mut car = race.entries.into_iter().next().ok_or_else(|| bad(&"no entry"))?;
        crate::garage::parts::fit(&mut car.spec, &totals);
        finish(car, grid, turbo, seat, wheel).map_err(|e| bad(&e))
    }

    fn build_in(&self, root: &Path, id: &str, grid: u8, options: RaceOptions, on: Tires) -> Result<Built, String> {
        let bad = |e: &dyn std::fmt::Display| format!("{id}: {e}");
        // (the course is the race's: only the entry is kept)
        let (race, turbo, seat, wheel) = match id.strip_prefix("gt2-") {
            Some(code) => {
                // (an edition's car, named by a request: the pools have none; from its own disc's rows)
                let edition;
                let (code, data) = match code.split_once('~') {
                    Some((code, tag)) => {
                        let o = Ovol::shared(root).map_err(|e| bad(&e))?;
                        edition = self.data.edition(&o, tag).map_err(|e| bad(&e.0))?;
                        (code, &edition)
                    }
                    None => (code, self.data),
                };
                let code = CarId::from_code(code).ok_or_else(|| bad(&"not a GT2 car code"))?.0;
                let rows = &data.cars;
                let mut tune =
                    build::car_row(rows, code).and_then(|r| build::stock_setup(rows, r)).map_err(|e| bad(&e))?;
                if on == Tires::Dirt {
                    let f = Fitter::new(rows, &data.gear_fill, code).map_err(|e| bad(&e))?;
                    f.fit(&mut tune, tires()?, DIRT_TIRES).map_err(|e| bad(&e))?;
                }
                let b = data.free_drive_tuned(code, code, &tune, "", options, 0).map_err(|e| bad(&e.0))?;
                (b, tune.settings.turbo[0] != 0, None, Some(tune.wheel))
            }
            None => {
                let o = Ovol::shared(root).map_err(|e| bad(&e))?;
                let key = Key { id: id.into(), kind: Kind::Car.tag(), sub: 0 };
                let rec = o.read_record::<Car>(&key).ok_or_else(|| bad(&"no car record"))?.map_err(|e| bad(&e))?;
                let (p, turbo, b) = match on {
                    Tires::Stock => {
                        let p = self.presenter.present(&rec).map_err(|e| bad(&e))?;
                        let turbo = build::stock_setup_set(&p.rows).settings.turbo[0] != 0;
                        let b = self.data.free_drive_presented(&p, "", options, 0);
                        (p, turbo, b)
                    }
                    Tires::Dirt => {
                        // (as the shop fits them on a garage car: its whole set-up, then the tires)
                        let fit = |t: &Tune, new| {
                            let d = self.data;
                            own::present(&self.presenter, &rec, &d.cars, &d.gear_fill, t, new, Default::default())
                                .map_err(|e| bad(&e))
                        };
                        let mut t = fit(&Tune::default(), None)?.1;
                        own::put_stage(&mut t, tires()?, DIRT_TIRES);
                        let (p, t) = fit(&t, Some(PartKind::TiresFront))?;
                        let b = self.data.free_drive_own(&p, &t, "", options, 0);
                        (p, t.settings.turbo[0] != 0, b)
                    }
                };
                let b = b.map_err(|e| bad(&e.0))?;
                (b, turbo, crate::race::seat_of(id, &rec, &p), None)
            }
        };
        let car = race.entries.into_iter().next().ok_or_else(|| bad(&"no entry"))?;
        finish(car, grid, turbo, seat, wheel).map_err(|e| bad(&e))
    }
}

/// The car `car`, built, as an opponent at grid place `grid`.
fn finish(car: EntryCar, grid: u8, turbo: bool, seat: Option<vehicle::seat::Seat>, wheel: Option<u32>) -> Result<Built, String> {
    if engine::engine_block(&car.spec).omega.is_empty() || car.spec.body.weight.0 <= 0 {
        return Err("no power figure".into());
    }
    let power_w = engine::shown_power(&car.spec).power_kw() * 1000.0;
    let raced = Raced { power_w, kg: car.spec.body.weight.0, turbo };
    Ok(Built { entry: EntryCar { grid: Some(grid), driver: DriverKind::Ai, ..car }, raced, seat, wheel })
}
