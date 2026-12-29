//! The race spec values the part rules measure ([`METRICS`], [`values`]), and the helpers that read a part row
//! and a list of numbers: a shop kind's set-up slot ([`slot`]), a row's fields ([`fields`], [`row_text`]) and
//! percentiles ([`spread`]).

use cardb::RaceSpec;
use cardb::engine::{engine_block, shown_power_of};
use cardb::tune::PartKind;
use ovol::models::records::gt2_rows::CarRows;

/// One measured value of a race spec: name, unit, and how a generated part would change it.
pub struct Metric {
    pub name: &'static str,
    pub unit: &'static str,
}

macro_rules! metrics {
    ($($n:literal $u:literal),* $(,)?) => { &[$(Metric { name: $n, unit: $u }),*] };
}

/// The race spec values measured, in [`values`] order.
pub const METRICS: &[Metric] = metrics!(
    "power_kw" "kW (shown)",
    "torque_nm" "N.m (shown)",
    "power_rpm" "rpm (shown)",
    "torque_curve" "per-point torque, median",
    "torque_low" "per-point torque, lower half",
    "torque_high" "per-point torque, upper half",
    "rev_limit_rpm" "rpm",
    "redline_rpm" "rpm",
    "weight_kg" "kg",
    "yaw_inertia" "x400 byte",
    "roll_inertia" "x400 byte",
    "cd" "Cd x100",
    "downforce_f" "Cl x100",
    "downforce_r" "Cl x100",
    "track_f" "mm",
    "track_r" "mm",
    "width" "mm",
    "engine_drag" "kgf.m byte",
    "clutch_inertia" "byte",
    "wheel_inertia_f" "byte",
    "wheel_inertia_r" "byte",
    "drive_inertia_f" "byte",
    "drive_inertia_r" "byte",
    "gear_count" "gears",
    "gear1" "ratio",
    "gear_top" "ratio",
    "gear_spread" "1st / top",
    "final_drive" "ratio",
    "ratios_adjustable" "0 / 1",
    "auto_level" "10 km/h",
    "brake_f" "byte",
    "brake_r" "byte",
    "brake_balance_f" "byte",
    "brake_balance_r" "byte",
    "lsd_kind_f" "kind",
    "lsd_kind_r" "kind",
    "lsd_initial_f" "step",
    "lsd_initial_r" "step",
    "lsd_accel_f" "step",
    "lsd_accel_r" "step",
    "lsd_decel_f" "step",
    "lsd_decel_r" "step",
    "spring_f" "step",
    "spring_r" "step",
    "stabilizer_f" "byte",
    "stabilizer_r" "byte",
    "bound_f" "high force byte",
    "rebound_f" "high force byte",
    "camber_f" "0.1 deg",
    "camber_r" "0.1 deg",
    "ride_f" "mm",
    "ride_r" "mm",
    "tire_grip_f" "byte",
    "tire_grip_r" "byte",
    "tire_lateral_f" "peak byte",
    "tire_lateral_r" "peak byte",
    "tire_width_f" "code",
    "tire_width_r" "code",
    "tcs_level" "byte",
    "asc_level" "byte",
    "boost_gauge" "x10",
    "boost_1" "x10",
    "boost_2" "x10",
);

pub(crate) fn ix(name: &str) -> usize {
    METRICS.iter().position(|m| m.name == name).unwrap_or(usize::MAX)
}

/// Every [`METRICS`] value of a race spec; None when its engine curve is empty (no shown power).
pub fn values(s: &RaceSpec) -> Option<Vec<f64>> {
    let eb = engine_block(s);
    if eb.omega.is_empty() {
        return None;
    }
    let sp = shown_power_of(&eb);
    let f = |x: i32| f64::from(x);
    let b = &s.body;
    let e = &s.engine;
    let g = &s.gearbox;
    let n = usize::from(g.gear_count).clamp(1, 7);
    let top = f(g.ratios[n].0);
    let first = f(g.ratios[1].0);
    let tq: Vec<f64> = eb.torque.iter().map(|&t| f64::from(t)).collect();
    let mean = |v: &[f64]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    let half = tq.len() / 2;
    let lateral = |a: usize| {
        let c = &s.tires[a].lateral;
        f64::from(*c.y.iter().take(usize::from(c.count).min(8)).max().unwrap_or(&0))
    };
    let su = &s.suspension;
    Some(vec![
        sp.power_kw(),
        sp.torque_nm(),
        f64::from(sp.power_rpm),
        mean(&tq),
        mean(&tq[..half.max(1).min(tq.len())]),
        mean(&tq[half.min(tq.len().saturating_sub(1))..]),
        f(e.rev_limit.0) * 100.0,
        f(e.redline.0) * 100.0,
        f(b.weight.0),
        f64::from(b.yaw_inertia_x400),
        f64::from(b.roll_inertia_x400),
        f(b.drag.0),
        f(b.downforce[0].0),
        f(b.downforce[1].0),
        f(b.track[0].0),
        f(b.track[1].0),
        f(b.width.0),
        f64::from(e.drag_kgfm),
        f64::from(g.clutch_inertia),
        f64::from(s.drivetrain.wheel_inertia[0]),
        f64::from(s.drivetrain.wheel_inertia[1]),
        f64::from(s.drivetrain.drive_inertia[0]),
        f64::from(s.drivetrain.drive_inertia[1]),
        f64::from(g.gear_count),
        first,
        top,
        if top > 0.0 { first / top } else { 0.0 },
        f(g.final_drive.0),
        f64::from(u8::from(g.adjustable)),
        f64::from(g.auto_level),
        f64::from(s.brakes.torque[0]),
        f64::from(s.brakes.torque[1]),
        f64::from(s.brakes.balance[0]),
        f64::from(s.brakes.balance[1]),
        f64::from(s.lsd.kind[0]),
        f64::from(s.lsd.kind[1]),
        f64::from(s.lsd.initial[0]),
        f64::from(s.lsd.initial[1]),
        f64::from(s.lsd.accel[0]),
        f64::from(s.lsd.accel[1]),
        f64::from(s.lsd.decel[0]),
        f64::from(s.lsd.decel[1]),
        f64::from(su[0].spring),
        f64::from(su[1].spring),
        f64::from(su[0].stabilizer),
        f64::from(su[1].stabilizer),
        f64::from(su[0].bound.high_force),
        f64::from(su[0].rebound.high_force),
        f(su[0].camber.0),
        f(su[1].camber.0),
        f(b.ride_height[0].0),
        f(b.ride_height[1].0),
        f64::from(s.tires[0].compound_grip),
        f64::from(s.tires[1].compound_grip),
        lateral(0),
        lateral(1),
        f64::from(s.tires[0].size.width_code),
        f64::from(s.tires[1].size.width_code),
        f64::from(s.assists.tcs_level),
        f64::from(s.assists.asc_level),
        f64::from(e.turbo.gauge_max_x10),
        f64::from(e.turbo.stages[0].boost_x10),
        f64::from(e.turbo.stages[1].boost_x10),
    ])
}

/// The set-up slot of a shop kind.
pub fn slot(kind: &str) -> Option<PartKind> {
    Some(match kind {
        "asc" => PartKind::Asc,
        "brakes" => PartKind::Brake,
        "brake_controller" => PartKind::BrakeController,
        "clutch" => PartKind::Clutch,
        "computer" => PartKind::Computer,
        "displacement" => PartKind::Displacement,
        "engine_balance" => PartKind::EngineBalance,
        "flywheel" => PartKind::Flywheel,
        "transmission" => PartKind::Gear,
        "intercooler" => PartKind::Intercooler,
        "weight_reduction" => PartKind::Lightweight,
        "lsd" => PartKind::Lsd,
        "muffler" => PartKind::Muffler,
        "na_tune" => PartKind::NaTune,
        "port_polish" => PartKind::PortPolish,
        "driveshaft" => PartKind::PropellerShaft,
        "racing_modification" => PartKind::RacingModify,
        "suspension" => PartKind::Suspension,
        "tcs" => PartKind::Tcs,
        "tires" => PartKind::TiresFront,
        "turbo" => PartKind::TurboKit,
        _ => return None,
    })
}

/// A typed row's `Debug` text as its numeric fields (`DbGear { owner: 1, n_gears: 5, ... }`); bools as 0 / 1.
pub fn fields(debug: &str) -> Vec<(String, f64)> {
    let inner = debug
        .split_once('{')
        .map_or("", |x| x.1)
        .trim_end()
        .trim_end_matches('}');
    inner
        .split(',')
        .filter_map(|p| {
            let (k, v) = p.split_once(':')?;
            let v = v.trim();
            let x = match v {
                "true" => 1.0,
                "false" => 0.0,
                _ => v.parse::<f64>().ok()?,
            };
            Some((k.trim().to_string(), x))
        })
        .collect()
}

/// Row `i` of the table a shop kind's slot reads, as `Debug` text.
pub fn row_text(r: &CarRows, kind: &str, i: usize) -> Option<String> {
    fn d<T: std::fmt::Debug>(t: &[T], i: usize) -> Option<String> {
        t.get(i).map(|x| format!("{x:?}"))
    }
    match kind {
        "asc" => d(&r.asc, i),
        "brakes" => d(&r.brake, i),
        "brake_controller" => d(&r.brake_controller, i),
        "clutch" => d(&r.clutch, i),
        "computer" => d(&r.computer, i),
        "displacement" => d(&r.displacement, i),
        "engine_balance" => d(&r.engine_balance, i),
        "flywheel" => d(&r.flywheel, i),
        "transmission" => d(&r.gear, i),
        "intercooler" => d(&r.intercooler, i),
        "weight_reduction" => d(&r.lightweight, i),
        "lsd" => d(&r.lsd, i),
        "muffler" => d(&r.muffler, i),
        "na_tune" => d(&r.na_tune, i),
        "port_polish" => d(&r.port_polish, i),
        "driveshaft" => d(&r.propeller_shaft, i),
        "racing_modification" => d(&r.racing_modify, i),
        "suspension" => d(&r.suspension, i),
        "tcs" => d(&r.tcs, i),
        "tires" => d(&r.tires_front, i),
        "turbo" => d(&r.turbo_kit, i),
        _ => None,
    }
}

/// The 10th, 50th and 90th percentile (nearest rank) of `v`.
pub fn spread(v: &mut [f64]) -> Option<[f64; 3]> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let at = |p: f64| v[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
    Some([at(0.1), at(0.5), at(0.9)])
}
