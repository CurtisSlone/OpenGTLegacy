//! What the GT2 presenter reads from GT2's own data, once: the car rows and model boxes of `gt2-classic-cars`, the
//! chosen donor's GT2 car record (its spec), and what GT2's import rules take from the rows: the per-kind
//! records, the downforce by layout and the twin keys.

use std::collections::BTreeMap;

use engine_core::units::W_PER_DISC_PS;
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use ovol::models::records::gt2_classic::{CarModelBox, Gt2Classic};
use ovol::models::records::gt2_rows::{self as r, CarRows, DbCar};
use ovol::models::records::spec::CarSpec;

use crate::fit::interp;
use crate::gt2;
use crate::rows::{CarRowSet, PartRows};

/// GT2's 5-character car code as its number (`c-30n`: 6 bits a character).
pub fn car_code(s: &str) -> Option<u32> {
    ovol::models::records::codes::pack_code(s)
}

/// GT2's per-kind stock records: the most common value over GT2's cars of the kind (ties: the larger value).
#[derive(Clone, Debug)]
pub struct KindRecords {
    /// The stock tires' compound rows (front, rear) and the front's surface row.
    pub compound_rows: [u16; 2],
    pub surface_row: u16,
    /// The steering, ASC and TCS rows of the first car holding the most common steering and aids.
    pub steer: r::DbSteer,
    pub asc: r::DbAsc,
    pub tcs: r::DbTcs,
}

/// One GT2 car's twin key.
#[derive(Clone, Copy, Debug)]
struct TwinKey {
    wheelbase_mm: u32,
    length_mm: u32,
    ps: u32,
    layout: u8,
    mass_kg: u32,
}

/// GT2's data the presenter reads.
pub struct Gt2Base {
    pub rows: CarRows,
    pub models: Vec<CarModelBox>,
    /// GT2's car records by code (`uv12n`) held in memory (empty when read from a volume: the donor's record is read
    /// when it is chosen, [`Gt2Base::donor_record`]).
    pub records: BTreeMap<String, Car>,
    /// Road, race.
    pub kinds: [KindRecords; 2],
    /// Downforce (front, rear) by layout of GT2's road cars, the layout's index.
    pub cl_by_layout: BTreeMap<u8, [u8; 2]>,
    twins: Vec<(String, TwinKey)>,
}

/// GT2's car code back to text.
pub fn code_text(mut c: u32) -> String {
    const A: &[u8] = b"-0123456789abcdefghijklmnopqrstuvwxyz";
    let mut s = Vec::new();
    while c != 0 {
        s.push(A.get((c & 63) as usize).copied().unwrap_or(b'?'));
        c >>= 6;
    }
    s.reverse();
    String::from_utf8_lossy(&s).into_owned()
}

fn mode<K: Ord + Clone>(items: impl Iterator<Item = K>) -> Option<K> {
    let mut c: BTreeMap<K, usize> = BTreeMap::new();
    for x in items {
        *c.entry(x).or_default() += 1;
    }
    c.into_iter().max_by_key(|x| x.1).map(|x| x.0)
}

/// Whether a GT2 car row is a race car (the row's +0x40 byte).
pub fn is_race(c: &DbCar) -> bool {
    c.upgrades_flag != 0
}

type SteerKey = ([u8; 6], [u8; 6], u8, u8);
type AidKey = (u8, u8, u8, u8, u8);

fn steer_key(s: &r::DbSteer) -> SteerKey {
    (
        [
            s.band_speed0,
            s.band_speed1,
            s.band_speed2,
            s.band_speed3,
            s.band_speed4,
            s.band_speed5,
        ],
        [
            s.band_angle0,
            s.band_angle1,
            s.band_angle2,
            s.band_angle3,
            s.band_angle4,
            s.band_angle5,
        ],
        s.max_angle,
        s.angle_b,
    )
}

fn aid_key(t: &r::DbTcs, a: &r::DbAsc) -> AidKey {
    (
        interp(t.min, t.max, t.steps, t.default),
        t.gain,
        t.steer_relief,
        a.gain,
        interp(a.min, a.max, a.steps, a.default),
    )
}

fn kind_records(sets: &[(bool, PartRows, &DbCar)], db: &CarRows, race: bool) -> Result<KindRecords, String> {
    let cars: Vec<&(bool, PartRows, &DbCar)> = sets.iter().filter(|x| x.0 == race).collect();
    let none = || format!("GT2 has no {} car records", if race { "race" } else { "road" });
    let cf = mode(cars.iter().map(|c| c.1.tires_front.compound)).ok_or_else(none)?;
    let cr = mode(cars.iter().map(|c| c.1.tires_rear.compound)).ok_or_else(none)?;
    let sf = mode(cars.iter().map(|c| c.1.tires_front.force_vol)).ok_or_else(none)?;
    let st = mode(cars.iter().map(|c| steer_key(&c.1.steer))).ok_or_else(none)?;
    let aid = mode(cars.iter().map(|c| aid_key(&c.1.tcs, &c.1.asc))).ok_or_else(none)?;
    let holder = cars
        .iter()
        .find(|c| steer_key(&c.1.steer) == st && aid_key(&c.1.tcs, &c.1.asc) == aid)
        .ok_or_else(none)?;
    let _ = db;
    Ok(KindRecords {
        compound_rows: [cf, cr],
        surface_row: sf,
        steer: holder.1.steer,
        asc: holder.1.asc,
        tcs: holder.1.tcs,
    })
}

fn classic(o: &Ovol, id: &str) -> Result<Gt2Classic, String> {
    let key = Key {
        id: id.to_string(),
        kind: Kind::Gt2Classic.tag(),
        sub: 0,
    };
    o.read_record::<Gt2Classic>(&key)
        .ok_or_else(|| format!("{id}: not installed"))?
        .map_err(|e| format!("{id}: {e:?}"))
}

impl Gt2Base {
    /// From GT2's installed volume: the car rows and model boxes only (one record). The donors' car records are read
    /// one at a time when a donor is chosen ([`Gt2Base::donor_record`]), not all of GT2's 600-odd cars up front.
    pub fn read(o: &Ovol) -> Result<Gt2Base, String> {
        let c = classic(o, "gt2-classic-cars")?;
        let rows = c.cars.ok_or("gt2-classic-cars: no car rows")?;
        let models = c.models.ok_or("gt2-classic-cars: no car models")?;
        Gt2Base::new(rows, models, BTreeMap::new())
    }

    /// GT2's car record of `code` (`uv12n`): from [`Gt2Base::records`] when held, else read from `o` (None: not
    /// installed or not readable, as a record missing from the map).
    pub fn donor_record(&self, o: Option<&Ovol>, code: &str) -> Option<Car> {
        if let Some(c) = self.records.get(code) {
            return Some(c.clone());
        }
        let key = Key {
            id: format!("gt2-{code}"),
            kind: Kind::Car.tag(),
            sub: 0,
        };
        o?.read_record::<Car>(&key).and_then(Result::ok)
    }

    pub fn new(rows: CarRows, models: Vec<CarModelBox>, records: BTreeMap<String, Car>) -> Result<Gt2Base, String> {
        let mut sets = Vec::with_capacity(rows.cars.len());
        for c in &rows.cars {
            sets.push((is_race(c), CarRowSet::stock_of(&rows, c)?.parts, c));
        }
        let kinds = [kind_records(&sets, &rows, false)?, kind_records(&sets, &rows, true)?];
        let mut cl: BTreeMap<u8, BTreeMap<[u8; 2], usize>> = BTreeMap::new();
        for (race, s, _) in &sets {
            if !race {
                *cl.entry(s.drivetrain.layout)
                    .or_default()
                    .entry([s.racing_modify.cl_f, s.racing_modify.cl_r])
                    .or_default() += 1;
            }
        }
        let cl_by_layout = cl
            .into_iter()
            .filter_map(|(l, m)| m.into_iter().max_by_key(|x| x.1).map(|x| (l, x.0)))
            .collect();
        let twins = sets
            .iter()
            .map(|(_, s, c)| {
                (
                    code_text(c.id),
                    TwinKey {
                        wheelbase_mm: u32::from(s.chassis.wheelbase),
                        length_mm: u32::from(s.chassis.length),
                        ps: u32::from(s.engine.power_ps),
                        layout: s.drivetrain.layout,
                        mass_kg: u32::from(s.chassis.mass),
                    },
                )
            })
            .collect();
        Ok(Gt2Base {
            rows,
            models,
            records,
            kinds,
            cl_by_layout,
            twins,
        })
    }

    /// A GT2 car row by code.
    pub fn car(&self, code: &str) -> Result<&DbCar, String> {
        let id = car_code(code).ok_or_else(|| format!("{code}: not a GT2 car code"))?;
        self.rows
            .cars
            .binary_search_by_key(&id, |c| c.id)
            .map(|i| &self.rows.cars[i])
            .map_err(|_| format!("{code}: not in GT2's car rows"))
    }

    /// A GT2 car's model box by code.
    pub fn model(&self, code: &str) -> Result<&CarModelBox, String> {
        let id = car_code(code).ok_or_else(|| format!("{code}: not a GT2 car code"))?;
        self.models
            .iter()
            .find(|m| m.car == id)
            .ok_or_else(|| format!("{code}: no model box"))
    }

    /// The kind's records (race: GT2's race cars).
    pub fn kind(&self, race: bool) -> &KindRecords {
        &self.kinds[usize::from(race)]
    }

    /// The GT2 twin of a record's spec ([`Gt2Base::twin`]): its wheelbase and length in whole mm, its catalog PS
    /// from the rated power, its layout and its mass in whole kg. A missing value is 0 (the layout 255).
    pub fn twin_of(&self, s: &CarSpec) -> Option<&str> {
        let mm = |x: Option<f64>| x.map_or(0, |v| (v * 1000.0).round() as u32);
        let ps = s.engine.rated.power_w.map_or(0, |w| (w / W_PER_DISC_PS).round() as u32);
        let layout = s.drivetrain.layout.map_or(255, gt2::layout_byte);
        let kg = s.body.mass_kg.map_or(0, |m| m.round() as u32);
        self.twin(mm(s.body.wheelbase_m), mm(s.body.length_m), ps, layout, kg)
    }

    /// The GT2 car with the same wheelbase, length, catalog PS and layout, the nearest mass
    /// (not loose; first in the rows' order on a tie).
    pub fn twin(&self, wheelbase_mm: u32, length_mm: u32, ps: u32, layout: u8, mass_kg: u32) -> Option<&str> {
        if ps == 0 || wheelbase_mm == 0 {
            return None;
        }
        self.twins
            .iter()
            .filter(|(_, g)| {
                g.wheelbase_mm == wheelbase_mm && g.length_mm == length_mm && g.ps == ps && g.layout == layout
            })
            .min_by_key(|(_, g)| g.mass_kg.abs_diff(mass_kg))
            .map(|(c, _)| c.as_str())
    }
}
