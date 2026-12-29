//! The rule the measured effects make, and the part options it gives a car of another title.
//!
//! **The rule** ([`Rule`], [`rules`]). Per item, operations on the spec's tunable paths (`spec::TUNABLE`) from
//! the medians: power as a scale of the torque curve, rev limit and redline as an add, weight and inertia as a
//! scale, aero, track, brakes, tire grip, engine drag and clutch inertia, ride height and camber, the final drive,
//! and the gear spread (a per-car `Set` of the ratios: each ratio's distance from top gear raised to the median
//! spread exponent). Values GT2's parts change that have no tunable path (LSD, ASC, TCS, brake controller,
//! springs and dampers as GT2's steps, turbo boost) are listed as not generated.
//!
//! **The options** ([`generate`]). An item is offered to a car when GT2 offers it to at least half the cars of
//! the car's group; its price is GT2's median for the car's price quarter (else its power quarter, else the
//! median of all).

use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::spec::CarSpec;
use ovol::models::records::tuning::{How, Offered, Op, PartOption, Tuning};
use ovol::models::records::value::Value;

use crate::measure::{Change, Effects, band, group, measure};

/// How a generated operation gets its operand.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    /// The same number on every car.
    Fixed(f64),
    /// Gear ratios: each ratio's distance from top gear raised to this exponent (a per-car `Set`).
    Spread(f64),
}

/// One generated operation.
#[derive(Clone, Debug, PartialEq)]
pub struct OpRule {
    pub path: &'static str,
    pub how: How,
    pub operand: Operand,
}

/// The rule for one item.
#[derive(Clone, Debug, Default)]
pub struct Rule {
    pub item: u8,
    pub kind: &'static str,
    pub stage: u8,
    pub ops: Vec<OpRule>,
    /// Values GT2's rows change (the median moves) that no tunable path holds.
    pub not_generated: Vec<String>,
}

/// The values the rule turns into operations, and how: (metric, path, how, scale of a difference to the path's
/// unit).
pub(crate) const MAPPED: &[(&str, &str, How, f64)] = &[
    ("power_kw", "engine.torque_curve", How::Scale, 1.0),
    ("rev_limit_rpm", "engine.rev_limit_rpm", How::Add, 1.0),
    ("redline_rpm", "engine.redline_rpm", How::Add, 1.0),
    ("weight_kg", "body.mass_kg", How::Scale, 1.0),
    ("yaw_inertia", "body.inertia.yaw_kgm2", How::Scale, 1.0),
    ("roll_inertia", "body.inertia.roll_kgm2", How::Scale, 1.0),
    ("cd", "aero.cd", How::Scale, 1.0),
    ("downforce_f", "aero.cl.0", How::Add, 0.01),
    ("downforce_r", "aero.cl.1", How::Add, 0.01),
    ("track_f", "body.track_m.0", How::Scale, 1.0),
    ("track_r", "body.track_m.1", How::Scale, 1.0),
    ("engine_drag", "engine.drag_nm", How::Scale, 1.0),
    ("clutch_inertia", "gearbox.clutch.inertia_kgm2", How::Scale, 1.0),
    ("final_drive", "gearbox.final_drive", How::Scale, 1.0),
    ("brake_f", "brakes.torque_nm.0", How::Scale, 1.0),
    ("brake_r", "brakes.torque_nm.1", How::Scale, 1.0),
    ("camber_f", "axles.0.camber_rad", How::Add, 0.001_745_329_251_994_329_6),
    ("camber_r", "axles.1.camber_rad", How::Add, 0.001_745_329_251_994_329_6),
    ("ride_f", "body.ride_height_m.0", How::Add, 0.001),
    ("ride_r", "body.ride_height_m.1", How::Add, 0.001),
    ("tire_grip_f", "tires.0.compound.grip", How::Scale, 1.0),
    ("tire_grip_r", "tires.1.compound.grip", How::Scale, 1.0),
];

/// Values that describe a change already covered (shown torque, curve shape, the gear values the spread covers).
const COVERED: &[&str] = &[
    "torque_nm",
    "power_rpm",
    "torque_curve",
    "torque_low",
    "torque_high",
    "gear1",
    "gear_top",
    "gear_spread",
    "gear_count",
    "tire_lateral_f",
    "tire_lateral_r",
    "tire_width_f",
    "tire_width_r",
    "width",
];

/// A change counts when the median moves: a ratio off 1 by more than 0.1 %, or a difference other than 0.
fn moves(c: &Change, how: How) -> bool {
    match how {
        How::Scale => c.ratio.is_some_and(|r| (r[1] - 1.0).abs() > 0.001),
        _ => c.delta.is_some_and(|d| d[1] != 0.0),
    }
}

/// A number at four decimals: every generated operand is stored at this precision,
/// so an install's bytes do not depend on the last bits of a median or of the platform's `ln`.
pub fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// The rules from the measured effects: one per item.
pub fn rules(e: &Effects) -> Vec<Rule> {
    e.items
        .iter()
        .map(|it| {
            let mut ops = Vec::new();
            let mut not = Vec::new();
            for c in &it.spec {
                if let Some(&(_, path, how, k)) = MAPPED.iter().find(|m| m.0 == c.name) {
                    if moves(c, how) {
                        let v = r4(match how {
                            How::Scale => c.ratio.map_or(1.0, |r| r[1]),
                            _ => c.delta.map_or(0.0, |d| d[1]) * k,
                        });
                        ops.push(OpRule {
                            path,
                            how,
                            operand: Operand::Fixed(v),
                        });
                    }
                } else if c.name == "gear_spread" {
                    // the exponent that moves each car's spread to its fitted spread, its median
                    if let Some(k) = it.spread_exponent.map(|x| r4(x[1])).filter(|k| (k - 1.0).abs() > 0.001)
                        && moves(c, How::Scale)
                    {
                        ops.push(OpRule {
                            path: "gearbox.ratios",
                            how: How::Set,
                            operand: Operand::Spread(k),
                        });
                    }
                } else if !COVERED.contains(&c.name.as_str()) && (moves(c, How::Add) || moves(c, How::Scale)) {
                    not.push(c.name.clone());
                }
            }
            Rule {
                item: it.item,
                kind: it.kind,
                stage: it.stage,
                ops,
                not_generated: not,
            }
        })
        .collect()
}

/// The peak power of a spec's torque curve, kW (rpm x N.m), and the curve's peak torque.
pub fn peak(s: &CarSpec) -> Option<(f64, f64)> {
    let c = s.engine.torque_curve.as_ref()?;
    let kw = c
        .iter()
        .map(|p| p[0] * p[1] * std::f64::consts::TAU / 60.0 / 1000.0)
        .fold(0.0, f64::max);
    let nm = c.iter().map(|p| p[1]).fold(0.0, f64::max);
    Some((kw * s.engine.power_multiplier.unwrap_or(1.0), nm))
}

/// The gear ratios with the spread rule: `top x (r / top) ^ k` (top gear kept), each at three decimals (GT2's
/// ratio unit, so the stored list does not depend on the platform's `powf`).
pub fn spread_ratios(r: &[f64], k: f64) -> Vec<f64> {
    let top = r.last().copied().unwrap_or(1.0);
    if top <= 0.0 {
        return r.to_vec();
    }
    r.iter()
        .map(|x| (top * (x / top).powf(k) * 1000.0).round() / 1000.0)
        .collect()
}

/// GT2's measured effects and rules, from an installed GT2 OVol (its `gt2-classic-cars` rows and the gearbox
/// fill table of `gt2-classic`).
pub fn from_install(o: &ovol::io::Ovol) -> Result<(Effects, Vec<Rule>), String> {
    use ovol::models::container::{key::Key, kind::Kind};
    use ovol::models::records::gt2_classic::{CARS_ID, Gt2Classic, TABLES_ID};
    let read = |id: &str| -> Result<Gt2Classic, String> {
        o.read_record::<Gt2Classic>(&Key {
            id: id.to_string(),
            kind: Kind::Gt2Classic.tag(),
            sub: 0,
        })
        .ok_or_else(|| format!("no {id} (GT2's classic data)"))?
        .map_err(|e| format!("{id}: {e}"))
    };
    let rows = read(CARS_ID)?.cars.ok_or_else(|| format!("{CARS_ID}: no car rows"))?;
    let fill = read(TABLES_ID)?
        .tables
        .ok_or_else(|| format!("{TABLES_ID}: no tables"))?
        .gear_fill;
    let e = measure(&rows, &fill);
    if e.cars == 0 {
        return Err(format!("{CARS_ID}: no car could be measured"));
    }
    let rs = rules(&e);
    Ok((e, rs))
}

/// The `Car.tuning` an install writes for a car of another title, or None for a car
/// that cannot be presented to GT2: one with no mass or no engine curve of its own (a blank record).
pub fn tuning_for(car: &Car, e: &Effects, rules: &[Rule]) -> Option<Tuning> {
    let s = &car.spec;
    let curve = s.engine.torque_curve.as_ref().is_some_and(|c| !c.is_empty());
    (s.body.mass_kg.is_some_and(|m| m > 0.0) && curve).then(|| generate(car, e, rules))
}

/// The generated `Car.tuning` of a car of another title: 50 options, one per GT2 shop item in ID order, kind and
/// stage as GT2's, price and offered from the rule, the effect the rule's operations (the gears a `Set` of the
/// car's own ratios; left out when the record has no usable ratios: fewer than two, or one not above 0).
pub fn generate(car: &Car, e: &Effects, rules: &[Rule]) -> Tuning {
    let race = car.description.kind == Some(CarKind::Race);
    let turbo = car
        .spec
        .engine
        .turbo
        .as_ref()
        .is_some_and(|t| t.gauge_max.is_some_and(|g| g > 0.0) || !t.stages.is_empty());
    let g = group(race, turbo);
    let price_band = car
        .description
        .price
        .filter(|p| *p > 0)
        .map(|p| band(&e.price_edges, f64::from(p)));
    let power_band = car
        .spec
        .engine
        .rated
        .power_w
        .or_else(|| peak(&car.spec).map(|p| p.0 * 1000.0))
        .filter(|w| *w > 0.0)
        .map(|w| band(&e.power_edges, w / 1000.0));
    let parts = e
        .items
        .iter()
        .zip(rules)
        .map(|(it, r)| {
            let offered = it.offer_rate[g].is_some_and(|x| x >= 0.5);
            let price = price_band
                .and_then(|b| it.price_by_car_price[b])
                .or_else(|| power_band.and_then(|b| it.price_by_power[b]))
                .or(it.price.map(|p| p[1]))
                .map(|p| p.round() as u32);
            let mut effect = Vec::new();
            for o in &r.ops {
                let value = match o.operand {
                    // kept when the record lacks the value: the presented car's rows have it
                    Operand::Fixed(v) => Value::Number(v),
                    Operand::Spread(k) => match &car.spec.gearbox.ratios {
                        Some(rs) if rs.len() > 1 && rs.iter().all(|x| x.is_finite() && *x > 0.0) => {
                            Value::List(spread_ratios(rs, k).into_iter().map(Value::Number).collect())
                        }
                        _ => continue,
                    },
                };
                effect.push(Op {
                    path: o.path.to_string(),
                    how: o.how,
                    value,
                });
            }
            PartOption {
                kind: it.kind.to_string(),
                stage: it.stage,
                price: if offered { price } else { None },
                offered: if offered && price.is_some() {
                    Offered::Sold
                } else {
                    Offered::Locked
                },
                effect,
                params: Vec::new(),
            }
        })
        .collect();
    Tuning {
        parts,
        stock: Vec::new(),
    }
}
