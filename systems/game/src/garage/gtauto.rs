//! GT Auto's pages on the current garage car: the [`menu::gtauto`] page's
//! model worked out from the shop ([`super::shop`]) and GT2's settings rules (`cardb::settings`), and what its
//! actions do to the garage. Nothing here decides a price or a range of its own.

use menu::arcade::PowerCurve;
use engine_core::units::disc_ps_w;
use menu::garage::{Units, mass_text, power_text};
use career::parts::prize::Won;
use career::parts::oneoff::line as line_of;
use career::parts::{Effect, Make, PieceId, kit, serial, stock, vendor};
use menu::gtauto::{
    Category, Cell, GearChart, Grade, Kind, KitText, Mod, Model, Off, Outcome, PartKey, PartRow, SetRow, SetTab, State, Which,
};
use cardb::engine::{ShownPower, shown_power};
use cardb::fit::RACING_BODIES;
use cardb::own::speed_kmh;
use cardb::settings::{Ranges, Rows, Setting};
use cardb::setup::{self, SETUP_SIZE};
use cardb::shop::{Item, KINDS, ShopKind, kind_of};
use cardb::tune::{PartKind, Tune};

use super::parts::{At, Part};
use super::shop::{Buy, Offer, Refusal, Shop, Work};
use super::{Garage, OwnedCar, wheels};

mod kinds;

/// The presets a car keeps.
pub const PRESETS: usize = 3;

/// The Shop's categories: GT2's tune shop's, each with its pictures' name and its kinds in GT2's order (ovl0
/// `8005C2D4`, `8005C2F4`, `8005C314`; the LSD is in Drivetrain, where the shop sells it). The wheels join the tires.
const CATEGORIES: [(&str, &str, &[&str]); 8] = [
    ("muffler", "Muffler", &["muffler"]),
    ("brakes", "Brakes", &["brakes", "brake_controller"]),
    ("engine", "Engine", &["computer", "na_tune", "port_polish", "engine_balance", "displacement"]),
    ("drivetrain", "Drivetrain", &["transmission", "clutch", "driveshaft", "flywheel", "lsd"]),
    ("turbo", "Turbo", &["turbo", "intercooler"]),
    ("suspension", "Suspension", &["suspension"]),
    ("tires", "Tires", &["tires", menu::gtauto::wheels::KIND]),
    ("others", "Others", &["asc", "tcs", "weight_reduction", "racing_modification"]),
];

/// The car's slots, in the Installed page's order: the chassis and the drivetrain, then the engine and the rest.
const SLOTS: [&str; 22] = [
    "suspension",
    "brakes",
    "brake_controller",
    "tires",
    menu::gtauto::wheels::KIND,
    "transmission",
    "clutch",
    "driveshaft",
    "flywheel",
    "lsd",
    "weight_reduction",
    "computer",
    "na_tune",
    "port_polish",
    "engine_balance",
    "displacement",
    "muffler",
    "turbo",
    "intercooler",
    "asc",
    "tcs",
    "racing_modification",
];

/// A stage's own word (`Stage 3`, `Racing`; none where the kind has one stage), and the word over its column.
fn stage_words(kind: &ShopKind, stage: u8) -> (String, String) {
    let of = |names: &[&str]| usize::from(stage).checked_sub(1).and_then(|k| names.get(k).copied()).unwrap_or_default().to_string();
    let same = |names: &[&str]| (of(names), of(names));
    match kind.id {
        _ if stage == 0 => (String::new(), "Original".into()),
        "suspension" | "flywheel" | "muffler" => same(&["Sports", "Semi-racing", "Racing"]),
        "tires" => (
            of(&["Sports", "Racing hard", "Racing medium", "Racing soft", "Racing super soft", "Simulation", "Dirt"]),
            of(&["Sports", "Hard", "Medium", "Soft", "S. soft", "Sim.", "Dirt"]),
        ),
        "transmission" => same(&["Close", "Super close", "Full custom"]),
        "clutch" => same(&["Single plate", "Twin plate", "Triple plate"]),
        "lsd" => (
            of(&["1-way", "2-way", "1.5-way", "Full custom", "Yaw control"]),
            of(&["1-way", "2-way", "1.5-way", "Full", "Yaw"]),
        ),
        "intercooler" => same(&["Sports", "Racing"]),
        // (no car is offered the second displacement)
        _ if kind.stages == 1 || (kind.id == "displacement" && stage == 1) => (String::new(), "Upgrade".into()),
        _ => (format!("Stage {stage}"), format!("Stage {stage}")),
    }
}

/// `name` in small letters, inside a sentence (`NA tune` and `LSD` keep theirs).
fn small(name: &str) -> String {
    let one = |w: &str| if w.len() > 1 && w.chars().all(char::is_uppercase) { w.to_string() } else { w.to_lowercase() };
    name.split(' ').map(one).collect::<Vec<_>>().join(" ")
}

/// What a stage is called (stage 0: the part the car came with).
pub fn stage_name(kind: &ShopKind, stage: u8, plain: &str) -> String {
    let word = |names: &[&str]| usize::from(stage).checked_sub(1).and_then(|k| names.get(k).copied().map(String::from));
    let low = small(plain);
    if stage == 0 {
        return format!("Original {low}");
    }
    let with = |names: &[&str]| word(names).map(|w| format!("{w} {low}"));
    match kind.id {
        "suspension" | "flywheel" | "muffler" => with(&["Sports", "Semi-racing", "Racing"]),
        "tires" => {
            let words =
                ["Sports", "Racing hard", "Racing medium", "Racing soft", "Racing super soft", "Simulation", "Dirt"];
            word(&words).map(|w| format!("{w} tires"))
        }
        "transmission" => with(&["Close", "Super close", "Full custom"]),
        "clutch" => word(&["Single plate", "Twin plate", "Triple plate"]).map(|w| format!("{w} clutch")),
        // (no car is offered stage 2)
        "displacement" if stage == 1 => Some(plain.to_string()),
        "lsd" => word(&["1-way", "2-way", "1.5-way", "Full custom", "Yaw control"]).map(|w| format!("{w} LSD")),
        "intercooler" => with(&["Sports", "Racing"]),
        _ => None,
    }
    .unwrap_or_else(|| if kind.stages == 1 { plain.to_string() } else { format!("{plain} stage {stage}") })
}

/// What a kind is for, in a few words.
fn about(kind: &str, stage: u8) -> &'static str {
    match (kind, stage) {
        ("suspension", 1) => "Opens dampers and camber",
        ("suspension", 2) => "Opens ride height, dampers, camber",
        ("suspension", _) => "Opens every suspension setting",
        ("tires", 7) => "For dirt and snow courses",
        ("tires", 6) => "Grip like road tires",
        ("tires", _) => "More grip",
        ("brakes", _) => "Stronger brakes",
        ("brake_controller", _) => "Opens front and rear brake balance",
        ("transmission", 3) => "Opens the gear ratios",
        ("transmission", _) => "Closer gear ratios",
        ("clutch" | "flywheel", _) => "Less weight to turn",
        ("driveshaft", _) => "Less weight to turn",
        ("lsd", 4..) => "Opens the differential's settings",
        ("lsd", _) => "Less wheel spin out of corners",
        ("asc", _) => "Stability control, with a setting",
        ("tcs", _) => "Traction control, with a setting",
        ("weight_reduction", _) => "Less weight",
        ("racing_modification", _) => "Racing body, less weight, downforce",
        ("computer" | "na_tune" | "port_polish" | "engine_balance" | "displacement", _) => "More power",
        ("turbo" | "intercooler" | "muffler", _) => "More power",
        _ => "",
    }
}

/// The settings' tabs: the name, front and rear, the settings, what an empty one says, and the part that opens it.
const TABS: [(&str, bool, &[Setting], &str, &str); 5] = [
    (
        "Suspension",
        true,
        &[
            Setting::Spring,
            Setting::RideHeight,
            Setting::DamperBound,
            Setting::DamperRebound,
            Setting::Camber,
            Setting::Toe,
            Setting::Stabilizer,
        ],
        "Fit a sports, semi-racing or racing suspension to set it.",
        "suspension",
    ),
    (
        "Brakes",
        true,
        &[Setting::BrakeBalance],
        "Fit a brake controller to set the brake balance.",
        "brake_controller",
    ),
    (
        "Gearbox",
        false,
        &[Setting::AutoGear, Setting::Gears],
        "Fit a full custom transmission to set the gear ratios.",
        "transmission",
    ),
    (
        "Aero",
        true,
        &[Setting::Downforce],
        "The downforce of this car cannot be set.",
        "racing_modification",
    ),
    (
        "Differential",
        true,
        &[
            Setting::LsdInitial,
            Setting::LsdAccel,
            Setting::LsdDecel,
            Setting::YawControl,
            Setting::Asc,
            Setting::Tcs,
        ],
        "Fit a full custom LSD, ASC or TCS to set them.",
        "lsd",
    ),
];
const GEAR_TAB: usize = 2;

/// A setting's name and what it does.
fn setting_text(s: Setting, one_damper: bool) -> (&'static str, &'static str) {
    use Setting::*;
    match s {
        Spring => ("Springs", "Stiffer springs roll and dive less. Softer ones keep the tires on bumps."),
        RideHeight => ("Ride height", "Lower moves less weight from side to side in a corner."),
        DamperBound if one_damper => ("Dampers", "How firmly the springs are held while they move."),
        DamperBound => ("Bound", "How firmly the dampers hold the springs while they are pushed together."),
        DamperRebound => ("Rebound", "How firmly the dampers hold the springs while they open again."),
        Camber => ("Camber", "Tilts the wheel tops in: more grip in corners, less in a straight line."),
        Toe => ("Toe", "Above 0 the wheels point in: steadier. Below 0 the car turns in sooner."),
        Stabilizer => ("Stabilizers", "Stiffer rolls less, and that end of the car lets go sooner."),
        BrakeBalance => ("Balance", "How strongly each end brakes."),
        Gears => ("Gear", "Higher numbers pull harder, lower numbers go faster."),
        AutoGear => ("Auto setting", "Sets all gears at once for a top speed."),
        LsdInitial => ("LSD initial", "How much the wheels are held together at all times."),
        LsdAccel => ("LSD acceleration", "How much they are held together on the throttle."),
        LsdDecel => ("LSD deceleration", "How much they are held together off the throttle."),
        YawControl => ("Yaw control", "How much the rear wheels help the car turn."),
        Asc => ("ASC", "Stability control: how early it steps in."),
        Tcs => ("TCS", "Traction control: how early it steps in."),
        Downforce => ("Downforce", "More grip at speed, a lower top speed."),
    }
}

/// A setting's picture, and the kinds whose graded part opens its range wider.
fn setting_art(s: Setting, one_damper: bool) -> (&'static str, &'static [&'static str]) {
    use Setting::*;
    const SUSPENSION: &[&str] = &["suspension"];
    const LSD: &[&str] = &["lsd"];
    match s {
        Spring => ("spring", SUSPENSION),
        RideHeight => ("ride_height", SUSPENSION),
        DamperBound if one_damper => ("damper", SUSPENSION),
        DamperBound => ("bound", SUSPENSION),
        DamperRebound => ("rebound", SUSPENSION),
        Camber => ("camber", SUSPENSION),
        Toe => ("toe", SUSPENSION),
        Stabilizer => ("stabilizer", SUSPENSION),
        BrakeBalance => ("brake_balance", &["brakes", "brake_controller"]),
        Gears | AutoGear => ("gears", &["transmission"]),
        LsdInitial => ("lsd_initial", LSD),
        LsdAccel => ("lsd_accel", LSD),
        LsdDecel => ("lsd_decel", LSD),
        YawControl => ("yaw_control", LSD),
        Asc => ("asc", &[]),
        Tcs => ("tcs", &[]),
        Downforce => ("downforce", &[]),
    }
}

/// A value in real units. GT2's steps: springs 6.9 / 245 kgf/mm from 1.6 at 10, ride height 1 mm, camber 0.1 degree,
/// toe 1/4096 turn a wheel, ratios a thousandth, downforce a hundredth (of the lift coefficient), auto 10 km/h.
fn value_text(s: Setting, v: i32, u: Units) -> String {
    let f = f64::from(v);
    match (s, u) {
        (Setting::Spring, _) => {
            let k = 1.6 + (f - 10.0) * 6.9 / 245.0;
            match u {
                Units::Metric => format!("{k:.2} kg/mm"),
                Units::Us => format!("{:.0} lb/in", k * 55.997),
            }
        }
        (Setting::RideHeight, Units::Metric) => format!("{v} mm"),
        (Setting::RideHeight, Units::Us) => format!("{:.2} in", f / 25.4),
        (Setting::Camber, _) => format!("{:.1} deg", f / 10.0),
        (Setting::Toe, _) => format!("{:.2} deg", f * 360.0 / 4096.0),
        (Setting::Gears, _) => format!("{:.3}", f / 1000.0),
        (Setting::AutoGear, Units::Metric) => format!("{} km/h", v * 10),
        (Setting::AutoGear, Units::Us) => format!("{:.0} mph", f * 10.0 / 1.609_344),
        (Setting::Downforce, _) => format!("{:.2}", f / 100.0),
        _ => v.to_string(),
    }
}

/// GT2's shown power as the page's curve.
pub(super) fn curve_of(sp: &ShownPower) -> Option<PowerCurve> {
    let points: Vec<[f32; 3]> = sp
        .rpm
        .iter()
        .zip(sp.ps_at.iter().zip(&sp.torque_at))
        .filter_map(|(&r, (ps, t))| {
            let (w, nm) = (disc_ps_w(f64::from((*ps)?)), f64::from((*t)?) / 10.0 * 9.806_65);
            Some([r as f32, w as f32, nm as f32])
        })
        .collect();
    (points.len() >= 2 && sp.power_ps > 0).then(|| PowerCurve {
        points,
        peak_w: [(sp.power_kw() * 1000.0) as f32, f32::from(sp.power_rpm)],
        peak_nm: [sp.torque_nm() as f32, f32::from(sp.torque_rpm)],
    })
}

/// What a set-up gives: GT2's shown power, and the weight.
#[derive(Clone)]
struct Figures {
    power: ShownPower,
    kg: f64,
    /// How much of the limit on graded parts is used.
    limit: f32,
}

impl Figures {
    fn of(shop: &Shop, c: &OwnedCar, w: &Work) -> Result<Figures, Refusal> {
        let spec = w.spec(shop, c)?;
        Ok(Figures {
            power: shown_power(&spec),
            kg: f64::from(spec.body.weight.0),
            limit: w.cap_used(shop, c)? as f32,
        })
    }

    /// Power, weight.
    fn texts(&self, u: Units) -> [String; 2] {
        [power_text(self.power.power_kw() * 1000.0), mass_text(self.kg, u)]
    }

    /// The lines that say what `new` changes.
    fn changes(&self, new: &Figures, u: Units) -> Vec<String> {
        let mut v = Vec::new();
        let w = |x: &Figures| power_text(x.power.power_kw() * 1000.0);
        let (a, b) = (w(self), w(new));
        if a != b {
            v.push(format!("{a} to {b}"));
        }
        if self.kg != new.kg {
            v.push(format!("{} to {}", mass_text(self.kg, u), mass_text(new.kg, u)));
        }
        let (a, b) = (self.power.rev_limit, new.power.rev_limit);
        if a != b {
            v.push(format!("Rev limit {a} to {b} rpm"));
        }
        v
    }
}

/// The page's work on a car, from opening to leaving.
pub struct Desk {
    /// The garage car.
    car: usize,
    /// Its set-up when the page was entered (Revert's).
    entered: Tune,
    /// The settings of the new kinds' parts then, and the parts that were on.
    dials: (std::collections::BTreeMap<u32, [i8; 2]>, Vec<u32>),
    /// A setting was changed and not saved yet, at this game time.
    pub unsaved: Option<f64>,
}

impl Desk {
    pub fn open(shop: &Shop, g: &Garage) -> Result<Desk, Refusal> {
        Desk::at(shop, g, g.current.ok_or(Refusal::NoCar)?)
    }

    /// The desk for garage car `car`, current or not.
    pub fn at(shop: &Shop, g: &Garage, car: usize) -> Result<Desk, Refusal> {
        let c = g.cars.get(car).ok_or(Refusal::NoCar)?;
        Ok(Desk {
            car,
            entered: shop.work(c)?.tune,
            dials: (c.dials.clone(), c.graded_on.clone()),
            unsaved: None,
        })
    }

    pub fn car(&self) -> usize {
        self.car
    }
}

/// An event's name by its content ID.
pub type EventNames<'a> = &'a dyn Fn(&str) -> String;

/// The whole page. `rows`: the Garage page's, one a car (names, roots, colors). `graded`: GT Auto sells graded parts and
/// shows the kits with the events their pieces come from (None: the `graded-parts` option is off).
pub fn model(
    shop: &Shop,
    g: &Garage,
    d: &Desk,
    rows: &[menu::garage::Row],
    graded: Option<EventNames<'_>>,
    u: Units,
) -> Model {
    let Some(c) = g.cars.get(d.car) else {
        return Model::default();
    };
    let row = rows.get(d.car);
    let mut m = Model {
        car_id: c.body.as_ref().unwrap_or(&c.id).clone(),
        car_title: row.map_or_else(|| c.id.split('-').next().unwrap_or("").to_string(), |r| r.title.clone()),
        car_root: row.and_then(|r| r.root.clone()),
        color: c.color,
        wheel: c.wheel(),
        wheels: wheels::lines(shop, g, c),
        car_name: row.map_or_else(|| c.id.clone(), |r| r.name.clone()),
        credits: g.progress.credits,
        ..Model::default()
    };
    m.days = graded.map(|_| stock::days_left(g.progress.day));
    if let Err(e) = fill(&mut m, shop, g, c, d, (rows, graded), u) {
        crate::race::log(&format!("gt auto: {}: {e}", c.id));
        m.refused = Some(format!("GT Auto cannot work on this car: {e}."));
    }
    m
}

fn fill(
    m: &mut Model,
    shop: &Shop,
    g: &Garage,
    c: &OwnedCar,
    d: &Desk,
    (rows, graded): (&[menu::garage::Row], Option<EventNames<'_>>),
    u: Units,
) -> Result<(), Refusal> {
    let w = shop.work(c)?;
    let now = Figures::of(shop, c, &w)?;
    m.curve = curve_of(&now.power);
    m.limit = now.limit;
    let stock = if graded.is_some() { g.stock_for(shop, d.car)? } else { Vec::new() };
    let mut fitted = Vec::new();
    for k in &KINDS {
        fitted.push((k, w.fitted(shop, c, k)?));
    }
    let v = View { shop, g, car: d.car, c, w: &w, fitted: &fitted, now: &now, rows, stock: &stock, names: graded, u };
    fill_parts(m, &v)?;
    fill_settings(m, shop, c, d, &w, &now, u)
}

/// The Settings alone, for the page before a race ([`crate::prerace`]). `row`: the car's line (its name and root).
pub fn settings_model(shop: &Shop, g: &Garage, d: &Desk, row: Option<&menu::garage::Row>, u: Units) -> Result<Model, Refusal> {
    let c = g.cars.get(d.car).ok_or(Refusal::NoCar)?;
    let mut m = Model {
        car_id: c.body.as_ref().unwrap_or(&c.id).clone(),
        car_title: row.map_or_else(String::new, |r| r.title.clone()),
        car_root: row.and_then(|r| r.root.clone()),
        car_name: row.map_or_else(|| c.id.clone(), |r| r.name.clone()),
        ..Model::default()
    };
    let w = shop.work(c)?;
    let now = Figures::of(shop, c, &w)?;
    m.curve = curve_of(&now.power);
    m.limit = now.limit;
    fill_settings(&mut m, shop, c, d, &w, &now, u)?;
    Ok(m)
}

/// The page's number for setting `s`.
pub fn number_of(s: Setting) -> Option<u8> {
    Setting::ALL.iter().position(|x| *x == s).map(|k| k as u8)
}

/// The page's settings side again, after a setting changed (the parts stay as they were, worked out again when the
/// player goes back to them).
pub fn settings_changed(m: &mut Model, shop: &Shop, g: &Garage, d: &Desk, u: Units) -> Result<(), Refusal> {
    let c = g.cars.get(d.car).ok_or(Refusal::NoCar)?;
    let w = shop.work(c)?;
    let now = Figures::of(shop, c, &w)?;
    fill_settings(m, shop, c, d, &w, &now, u)
}

fn fill_settings(
    m: &mut Model,
    shop: &Shop,
    c: &OwnedCar,
    d: &Desk,
    w: &Work,
    now: &Figures,
    u: Units,
) -> Result<(), Refusal> {
    let on = w.rows(shop, c)?;
    m.figures = now.texts(u);
    m.sets = set_tabs(shop, &on, &w.tune, c, u)?;
    kinds::add_settings(&mut m.sets, c, on.spec(&w.tune)?.gearbox.final_drive.0);
    m.gear_tab = Some(GEAR_TAB);
    m.gears = gear_chart(&on, &w.tune, &now.power, u)?;
    for (k, p) in m.presets.iter_mut().enumerate() {
        *p = c.presets.get(k).and_then(Option::as_ref).map(|b| preset_text(shop, c, &setup::decode(b)));
    }
    m.changed = changed(&on, &w.tune, &d.entered)? || {
        let mut was = c.clone();
        was.dials_back(&d.dials.0, &d.dials.1);
        was.dials != c.dials
    };
    Ok(())
}

/// Some open setting is not as `was` has it.
fn changed(on: &Rows<'_>, t: &Tune, was: &Tune) -> Result<bool, Refusal> {
    let mut back = *t;
    on.take(&mut back, was, &Setting::ALL)?;
    Ok(back.settings != t.settings)
}

/// What a preset was made on: the parts with settings.
fn preset_text(shop: &Shop, c: &OwnedCar, t: &Tune) -> String {
    let w = Work::held(*t, c.gt2_code().is_some());
    let mut v = Vec::new();
    for id in ["suspension", "brake_controller", "transmission", "lsd"] {
        let Some(k) = kind_of(id) else { continue };
        match w.fitted(shop, c, k) {
            Ok(s) if s > 0 => v.push(stage_name(k, s, &shop.kind_name(k))),
            _ => {}
        }
    }
    if v.is_empty() {
        "Made on original parts.".into()
    } else {
        format!("Made on {}.", v.join(", ").to_lowercase())
    }
}

/// A graded part's modifiers as the page's lines: one an effect, so two that change the same thing are added up.
fn mods_of(make: &Make, u: Units) -> Vec<Mod> {
    let mut sums: Vec<(Effect, i32)> = Vec::new();
    for (e, v) in make.mods.iter().flat_map(|m| &m.effects).map(|&(e, v)| (line_of(e), v)) {
        match sums.iter_mut().find(|(x, _)| *x == e) {
            Some((_, sum)) => *sum += v,
            None => sums.push((e, v)),
        }
    }
    sums.into_iter().map(|(e, v)| mod_line(e, v, u)).collect()
}

/// (Short names: two stand side by side under the picture, with their values.)
pub(super) fn mod_line(e: Effect, v: i32, u: Units) -> Mod {
    let f = f64::from(v);
    let percent = || format!("{:+.1}%", f / 100.0);
    let rpm = || format!("{v:+} rpm");
    let (name, value) = match e {
        Effect::PeakPower | Effect::HighRevs => ("High-rev power", percent()),
        Effect::MiddleRevs => ("Mid-rev power", percent()),
        Effect::LowTorque | Effect::LowRevs => ("Low-rev torque", percent()),
        Effect::AllTorque => ("Torque", percent()),
        Effect::Band => ("Powerband", rpm()),
        Effect::RevLimit | Effect::Limiter => ("Rev limit", rpm()),
        Effect::RevResponse => ("Response", percent()),
        Effect::Boost => ("Boost", percent()),
        Effect::Spool => ("Spool", rpm()),
        Effect::Lag => ("Boost lag", percent()),
        Effect::ShiftTime => ("Shift time", percent()),
        Effect::LsdLock => ("LSD lock", percent()),
        Effect::SettingRange => ("Settings", percent()),
        Effect::BrakeBalanceRange => ("Balance", percent()),
        Effect::RollStiffness => ("Anti-roll", percent()),
        Effect::CenterOfGravity => (
            "CG height",
            match u {
                Units::Metric => format!("{:+.0} mm", f / 1000.0),
                Units::Us => format!("{:+.2} in", f / 25_400.0),
            },
        ),
        Effect::UnsprungWeight => ("Unsprung", percent()),
        Effect::Weight => (
            "Weight",
            match u {
                Units::Metric => format!("{:+.1} kg", f / 1000.0),
                Units::Us => format!("{:+.1} lbs.", f / 453.592_37),
            },
        ),
        Effect::TireGrip => ("Grip", percent()),
        Effect::TireWear => ("Wear", percent()),
        Effect::WarmUp => ("Warm-up", percent()),
        Effect::BandShare => ("Powerband", percent()),
        Effect::RevLimitShare => ("Rev limit", percent()),
        Effect::SpoolShare => ("Spool", percent()),
        Effect::BallastWeight => return Mod { name: "Ballast".into(), ..mod_line(Effect::Weight, v, u) },
        Effect::BallastPlace => ("To the front", percent()),
        Effect::FrontRoll => ("Front bar", percent()),
        Effect::RearRoll => ("Rear bar", percent()),
        Effect::FrontDownforce => ("Downforce F", format!("{:+.3}", f / 10_000.0)),
        Effect::RearDownforce => ("Downforce R", format!("{:+.3}", f / 10_000.0)),
        Effect::Drag => ("Drag", format!("{:+.3}", f / 10_000.0)),
        Effect::FinalDrive => ("Final drive", percent()),
        Effect::WheelInertia => ("Rim inertia", percent()),
        Effect::AscEarly | Effect::TcsEarly => ("Earlier", percent()),
        Effect::AscHard => ("Braking", percent()),
        Effect::TcsHard => ("Cut", percent()),
        Effect::BrakeBias => ("Front bias", percent()),
        Effect::YawForce => ("Turn-in", percent()),
    };
    Mod { name: name.into(), value }
}

/// What the part rows are worked out from.
struct View<'a> {
    shop: &'a Shop,
    g: &'a Garage,
    car: usize,
    c: &'a OwnedCar,
    /// The car as it is, and its figures.
    w: &'a Work,
    /// The stage it has of every kind.
    fitted: &'a [(&'static ShopKind, u8)],
    now: &'a Figures,
    /// The Garage page's rows.
    rows: &'a [menu::garage::Row],
    stock: &'a [stock::Stocked],
    names: Option<EventNames<'a>>,
    u: Units,
}

/// The car's slots with their parts, the Shop's categories of them, the kits and the loose parts for other cars.
fn fill_parts(m: &mut Model, v: &View<'_>) -> Result<(), Refusal> {
    let offers = v.shop.offers(&v.c.id)?;
    let mut kinds = Vec::new();
    let slots: Vec<&str> = match v.shop.sells_kinds() {
        true => kinds::SLOTS.into_iter().filter(|id| !career::parts::kinds::is(id) || v.shop.sells_kind(id)).collect(),
        false => SLOTS.to_vec(),
    };
    for id in &slots {
        kinds.push(match (kind_of(id), career::parts::kinds::find(id)) {
            (Some(k), _) => part_kind(v, &offers, k)?,
            (None, Some(k)) => kinds::part_kind(v, k)?,
            (None, None) => wheels_kind(v),
        });
    }
    let place = |id: &str| slots.iter().position(|s| *s == id);
    // (wheels are GT2's: another title's car has no tile for them)
    let sold = |k: &usize| slots[*k] != menu::gtauto::wheels::KIND || kinds[*k].offered;
    m.cats = CATEGORIES
        .iter()
        .map(|(id, name, ids)| {
            // (a kind with no slot is not sold)
            let kinds: Vec<usize> = ids.iter().chain(kinds::joins(id)).filter_map(|k| place(k)).filter(sold).collect();
            let name = match *id {
                "tires" if kinds.len() > 1 => "Tires & Wheels",
                "turbo" if v.shop.sells_kinds() => "Forced Induction",
                _ => name,
            };
            Category { id: (*id).into(), name: name.into(), kinds }
        })
        .collect();
    for (at, p, make) in v.g.graded_parts().filter(|(at, ..)| *at == At::Loose) {
        if v.shop.price_under(v.c, p)?.is_none() {
            m.loose.extend(other_row(v, at, p, make));
        }
    }
    m.one_off = one_off_row(v)?;
    m.kits = v.names.map(|names| kit_rows(v, &kinds, names)).unwrap_or_default();
    m.kinds = kinds;
    Ok(())
}

/// One kind's parts, and the stages there are on this car.
fn part_kind(v: &View<'_>, offers: &[Offer], kind: &'static ShopKind) -> Result<Kind, Refusal> {
    let mut rows = Vec::new();
    standard_rows(&mut rows, v, offers, kind)?;
    graded_rows(&mut rows, v, kind.id)?;
    // (the original part alone: there is nothing to have)
    let offered = rows.len() > 1 || rows.first().is_some_and(|r| r.key.stage > 0);
    let stages = (0..=kind.stages)
        .filter(|s| *s == 0 || rows.iter().any(|r| r.col == *s))
        .map(|s| (s, stage_words(kind, s).1))
        .collect();
    Ok(Kind { id: kind.id.into(), name: v.shop.kind_name(kind), offered, stages, rows })
}

/// The wheels: one line that opens their sheet.
fn wheels_kind(v: &View<'_>) -> Kind {
    let can = wheels::offered(v.c);
    let on = wheels::on_car(v.c);
    let (maker, sub) = on.clone().unwrap_or_else(|| ("Original".into(), "As the car came".into()));
    let id = menu::gtauto::wheels::KIND;
    let row = PartRow {
        key: PartKey { kind: id.into(), stage: u8::from(on.is_some()), which: Which::Standard },
        name: "Wheels".into(),
        maker,
        sub,
        state: match can {
            Some(Err(why)) => State::Blocked(why.into()),
            _ => State::Opens,
        },
        ..v.row(v.as_is())
    };
    Kind { id: id.into(), name: "Wheels".into(), offered: can == Some(Ok(())), stages: Vec::new(), rows: vec![row] }
}

/// The page's word for a grade.
fn shown_grade(g: career::parts::Grade) -> Grade {
    match g {
        career::parts::Grade::Standard => Grade::Standard,
        career::parts::Grade::Budget => Grade::Budget,
        career::parts::Grade::Club => Grade::Club,
        career::parts::Grade::Tuned => Grade::Tuned,
        career::parts::Grade::Works => Grade::Works,
        career::parts::Grade::Kit => Grade::Kit,
        career::parts::Grade::Exclusive => Grade::Exclusive,
        career::parts::Grade::OneOff => Grade::OneOff,
    }
}

/// A graded part's row with nothing said of where it is: the car as it is.
fn plain_row(v: &View<'_>, part: &Part, make: &Make) -> Option<PartRow> {
    let w = v.as_is();
    let grade = make.grade();
    let exclusive = career::parts::exclusive::named(&part.kind, make);
    let maker = match (make.kit.and_then(PieceId::kit), exclusive) {
        (_, Some((_, p))) => p.name.to_string(),
        (Some(k), _) => format!("{} {}", career::parts::brand(&make.brand)?.name, k.name),
        _ => match &make.one_off {
            Some(o) => format!("{} {}", career::parts::brand(&make.brand)?.name, o.name),
            None => career::parts::brand(&make.brand)?.name.to_string(),
        },
    };
    // (an exclusive goes on as the car's highest stage)
    let goes_on = v.shop.offer_for(v.c, part).ok().flatten().map_or(part.stage, |o| o.item.stage());
    let stage = if exclusive.is_some() { goes_on } else { part.stage };
    let (name, word) = match career::parts::kinds::find(&part.kind) {
        Some(k) => kinds::names(k, stage),
        None => {
            let kind = kind_of(&part.kind)?;
            (stage_name(kind, stage, &v.shop.kind_name(kind)), stage_words(kind, stage).0)
        }
    };
    Some(PartRow {
        key: PartKey { kind: part.kind.clone(), stage: part.stage, which: Which::Owned(part.id) },
        name,
        stage: word,
        maker,
        col: goes_on,
        grade: shown_grade(grade),
        mods: mods_of(make, v.u),
        serial: serial(&part.kind, part.stage, make).unwrap_or_default(),
        kit: make.kit.and_then(|id| kit_text(v, id)).or_else(|| vendor_text(v, &part.kind, make)),
        ..v.row(w)
    })
}

/// A part that cannot go on this car: on another one, or not a part for this one.
fn other_row(v: &View<'_>, at: At, p: &Part, make: &Make) -> Option<PartRow> {
    let why = match at {
        At::Car(k) if v.g.cars[k].graded_on.contains(&p.id) => {
            format!("It is on the {}.", v.rows.get(k).map_or("other car", |r| &r.name))
        }
        _ => match p.made_for().filter(|l| !l.cars.contains(&v.c.id.as_str())) {
            Some(l) => format!("It fits only a {}.", l.name),
            None => "It does not fit this car.".to_string(),
        },
    };
    let row = plain_row(v, p, make)?;
    Some(PartRow { state: State::Blocked(why), sell: v.g.part_quote(v.shop, v.car, p.id).ok(), ..row })
}

/// The one-off for sale, when no part of this kind and stage goes on this car: what it is, and which of the player's cars it fits.
fn one_off_row(v: &View<'_>) -> Result<Option<PartRow>, Refusal> {
    let Some(s) = v.stock.iter().find(|s| s.make.one_off.is_some()) else { return Ok(None) };
    let part = Part { make: Some(s.make.clone()), ..Part::blank(s.kind, s.stage) };
    if v.shop.offer_for(v.c, &part)?.is_some() {
        return Ok(None);
    }
    let Some(row) = plain_row(v, &part, &s.make) else { return Ok(None) };
    let mut fits = Vec::new();
    let mut price = 0;
    for (k, c) in v.g.cars.iter().enumerate() {
        // (a car whose install is gone has no offers)
        let Ok(Some(o)) = v.shop.offer_for(c, &part) else { continue };
        fits.push(v.rows.get(k).map_or(c.id.as_str(), |r| &r.name));
        price = if fits.len() == 1 { career::parts::price(i64::from(o.price), &s.make) } else { price };
    }
    let why = match fits[..] {
        [] => "It fits none of your cars.".to_string(),
        [one] => format!("It fits your {one}, not this car."),
        [one, ..] => format!("It fits your {one} and {} more of your cars, not this one.", fits.len() - 1),
    };
    let state = State::Blocked(format!("{why} {}", last_days(v.g)));
    let key = PartKey { which: Which::Stock(row.serial.clone()), ..row.key.clone() };
    Ok(Some(PartRow { key, state, price, ..row }))
}

/// `Gone in 6 days.`: behind why it cannot be bought now, where the line is short.
fn gone_in(g: &Garage) -> String {
    match stock::days_left(g.progress.day) {
        1 => "Gone in 1 day.".into(),
        n => format!("Gone in {n} days."),
    }
}

/// `6 days left, then gone for good.`
fn last_days(g: &Garage) -> String {
    match stock::days_left(g.progress.day) {
        1 => "1 day left, then gone for good.".into(),
        n => format!("{n} days left, then gone for good."),
    }
}

/// The kit of the piece `id`: how much of it is on the car, and its bonuses with the reached ones marked.
fn kit_text(v: &View<'_>, id: PieceId) -> Option<KitText> {
    let k = id.kit()?;
    let on = v.c.parts.iter().filter(|p| v.c.graded_on.contains(&p.id)).filter_map(|p| p.make.as_ref());
    let on = kit::count(id.kit, on);
    let bonuses = k.bonuses.iter().map(|b| {
        let mut what: Vec<String> = b.effects.iter().map(|&(_, e, n)| mod_line(e, n, v.u)).map(|m| m.text()).collect();
        if usize::from(b.pieces) == k.pieces.len() {
            what.push("no losses".into());
        }
        (format!("{}: {}", b.pieces, what.join(", ")), b.pieces <= on)
    });
    Some(KitText { title: format!("{} kit, {on} of {} on the car", k.name, k.pieces.len()), bonuses: bonuses.collect() })
}

/// The bonus for two and three parts of the vendor of `make` on the car ([`vendor::matching`]), as a kit's is said. Not for
/// the tires: they are one part of the car, so a tire maker's never match.
fn vendor_text(v: &View<'_>, kind: &str, make: &Make) -> Option<KitText> {
    if kind == "tires" || vendor::of_one(&make.brand, [(kind, make)].into_iter()).is_empty() {
        return None;
    }
    let h = vendor::house(&make.brand)?;
    let on = v.c.parts.iter().filter(|p| v.c.graded_on.contains(&p.id));
    let kinds = vendor::of_one(&make.brand, on.filter_map(|p| Some((p.kind.as_str(), p.make.as_ref()?))));
    let on = kinds.len();
    // (an electronics maker adds what its parts on the car can do, and this one)
    let with: Vec<&str> = kinds.into_iter().chain([kind]).collect();
    let mut what: Vec<String> = vendor::step_bonus(h, &with).map(|(e, n)| mod_line(e, n, v.u).text()).collect();
    // (the ASC's and the TCS's are said in the same words)
    what.dedup();
    // (Kanjiru's brake controller has a range, which is no bonus for a match)
    if what.is_empty() {
        return None;
    }
    let what = what.join(", ");
    Some(KitText {
        title: format!("{} on the car: {on}", career::parts::brand(&make.brand)?.name),
        bonuses: vec![(format!("2 parts: {what}"), on >= 2), ("3 parts: the same again".into(), on >= 3)],
    })
}

/// Every kit's pieces: those owned or in stock as their own rows have them (found in `kinds`), the others with where they
/// come from.
fn kit_rows(v: &View<'_>, kinds: &[Kind], names: EventNames<'_>) -> Vec<PartRow> {
    let state = |s: &State| match s {
        State::Fitted => 0,
        State::Owned => 1,
        _ => 2,
    };
    let one = |(id, k, p): (PieceId, &'static kit::Kit, &'static kit::Piece)| {
        let make = id.make()?;
        let word = serial(p.kind, p.stage, &make)?;
        let from = match p.home {
            kit::Home::Stock => "GT Auto's stock".to_string(),
            kit::Home::Event(e) => names(e),
            kit::Home::Run400(_) => "Machine Test".to_string(),
        };
        let here = kinds.iter().flat_map(|k| &k.rows).filter(|r| r.serial == word).min_by_key(|r| state(&r.state));
        let owned = || v.g.graded_parts().find(|(.., m)| m.kit == Some(id));
        let row = match here {
            Some(r) if matches!(r.key.which, Which::Owned(_)) => r.clone(),
            _ => match (owned(), here) {
                (Some((at, p, m)), _) => other_row(v, at, p, m)?,
                (None, Some(r)) => r.clone(),
                (None, None) => {
                    let why = match p.home {
                        kit::Home::Stock => "Not yours yet. GT Auto has it in stock now and then.".into(),
                        kit::Home::Event(_) => format!("Not yours yet. Win {from}."),
                        kit::Home::Run400(ms) => format!("Not yours yet. Run 0-400 m in {} s.", seconds(ms)),
                    };
                    let blank = Part { make: Some(make.clone()), ..Part::blank(p.kind, p.stage) };
                    let row = plain_row(v, &blank, &make)?;
                    // (nobody's part: only an owned one has a number)
                    PartRow { state: State::Blocked(why), key: PartKey { which: Which::Stock(word), ..row.key.clone() }, price: 0, ..row }
                }
            },
        };
        Some(PartRow { sub: format!("{}, {from}", k.name), ..row })
    };
    kit::pieces().filter_map(one).collect()
}

/// `12.000`
pub(super) fn seconds(ms: u32) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// What Results says of a part won.
pub fn won_text(shop: Option<&Shop>, w: &Won) -> String {
    let Some(kind) = kind_of(w.kind) else { return "You won a part.".into() };
    let plain = shop.map_or_else(|| w.kind.replace('_', " "), |s| s.kind_name(kind));
    let name = stage_name(kind, w.stage, &plain);
    match w.make.kit.and_then(PieceId::kit) {
        Some(k) => format!("You won a part of the {} kit: {name}.", k.name),
        None => {
            let brand = career::parts::brand(&w.make.brand).map_or("", |b| b.name);
            format!("You won a part: {name} by {brand}, {}.", w.make.grade().name())
        }
    }
}

/// What having a part on does, for its row.
struct With {
    changes: Vec<String>,
    off: Vec<Off>,
    curve: Option<PowerCurve>,
    figures: [String; 2],
    limit: f32,
}

impl View<'_> {
    /// The car as it is.
    fn as_is(&self) -> With {
        With {
            changes: Vec::new(),
            off: Vec::new(),
            curve: None,
            figures: self.now.texts(self.u),
            limit: self.now.limit,
        }
    }

    /// The original part as it is on the car, with what `w` says of the car: what every row starts from.
    fn row(&self, w: With) -> PartRow {
        PartRow {
            key: PartKey { kind: String::new(), stage: 0, which: Which::Standard },
            name: String::new(),
            stage: String::new(),
            maker: "Original".into(),
            col: 0,
            sub: String::new(),
            note: String::new(),
            state: State::Owned,
            price: 0,
            for_good: false,
            changes: w.changes,
            curve: w.curve,
            bodies: Vec::new(),
            grade: Grade::Standard,
            mods: Vec::new(),
            serial: String::new(),
            figures: w.figures,
            sell: None,
            limit: w.limit,
            kit: None,
            off: w.off,
            needs: Vec::new(),
            later: false,
        }
    }

    /// The parts of the other kinds than `kind` that are on the car and not in `w`.
    fn off(&self, kind: &str, w: &Work) -> Result<Vec<Off>, Refusal> {
        let mut v = kinds::off(self, kind, w);
        for (k, stage) in self.fitted.iter().filter(|(k, n)| *n > 0 && k.id != kind) {
            if w.fitted(self.shop, self.c, k)? > 0 {
                continue;
            }
            let row = self.c.graded_of(k.id).and_then(|p| plain_row(self, p, p.make.as_ref()?));
            let (maker, grade) = row.map_or(("Standard".into(), Grade::Standard), |r| (r.maker, r.grade));
            let name = stage_name(k, *stage, &self.shop.kind_name(k));
            v.push(Off { kind: k.id.into(), stage: *stage, name, maker, grade });
        }
        Ok(v)
    }

    /// The car with a part of `kind` on, and what that changes.
    fn with(&self, kind: &str, got: Result<(Work, Option<String>), Refusal>) -> Result<With, Refusal> {
        let w = got?.0;
        let f = Figures::of(self.shop, self.c, &w)?;
        Ok(With {
            changes: self.now.changes(&f, self.u),
            off: self.off(kind, &w)?,
            curve: (f.power != self.now.power).then(|| curve_of(&f.power)).flatten(),
            figures: f.texts(self.u),
            limit: f.limit,
        })
    }

    /// The stages of its maker that the part `p` needs first, and its state for that (`state` when there are none).
    fn climb(&self, p: &Part, state: State) -> Result<(Vec<u8>, State), Refusal> {
        let needs = self.g.stages_missing(self.shop, self.car, p)?;
        let state = match p.make.as_ref().and_then(|m| career::parts::brand(&m.brand)) {
            Some(b) if !needs.is_empty() => {
                State::Blocked(format!("Needs {} stage {} first.", b.name, super::ladder::stages_text(&needs)))
            }
            _ => state,
        };
        Ok((needs, state))
    }

    /// A part that `needs` another first ([`Shop::missing`]) for sale at `price`, or why it cannot be bought now.
    fn sale(&self, needs: Option<Item>, price: i64) -> State {
        let held = self.g.progress.credits;
        if let Some(n) = needs {
            let n = stage_name(n.kind(), n.stage(), &self.shop.kind_name(n.kind()));
            State::Blocked(format!("Needs {} first.", small(&n)))
        } else if held < price {
            let more = menu::dealers::buy::credits_text(price - held);
            State::Blocked(format!("Not enough credits: {more} more needed."))
        } else {
            State::ForSale
        }
    }
}

/// The rows of GT2's own parts of one kind: the original part, then the stages offered or owned. Where parts stay on, what
/// is under a graded one is the part to go back to.
fn standard_rows(
    rows: &mut Vec<PartRow>,
    v: &View<'_>,
    offers: &[Offer],
    kind: &'static ShopKind,
) -> Result<(), Refusal> {
    let (shop, c) = (v.shop, v.c);
    let plain = shop.kind_name(kind);
    let fitted = v.w.fitted(shop, c, kind)?;
    let graded = c.graded_of(kind.id).map(|p| p.stage);
    let racing = kind.slot == PartKind::RacingModify;
    let items: Vec<Item> = (1..=kind.stages).filter_map(|s| Item::of(kind.id, s)).collect();
    let price = |i: Item| offers.iter().find(|o| o.item == i).map(|o| i64::from(o.price));
    let best = c.best_standard(kind.id);
    let (state, w) = match fitted {
        0 => (State::Fitted, v.as_is()),
        _ if shop.for_good(kind) && (graded.is_none() || best > 0) => {
            (State::Blocked("A part of this kind stays on for good.".into()), v.as_is())
        }
        _ => match v.with(kind.id, shop.with(c, kind, 0)) {
            Ok(w) => (State::Owned, w),
            // (a race car that came on a higher stage has no original one to go back to)
            Err(_) => (State::Blocked("This car came with a higher stage.".into()), v.as_is()),
        },
    };
    rows.push(PartRow {
        key: key(kind, 0),
        name: stage_name(kind, 0, &plain),
        note: "As the car came".into(),
        state,
        ..v.row(w)
    });
    for item in items {
        let (stage, owned) = (item.stage(), c.owns_standard(item));
        let on = if racing { fitted > 0 } else { fitted == stage && graded.is_none() };
        // (a kind the vendors make shows GT2's own only where the car has it)
        let sold = price(item).filter(|_| owned || on || shop.sells_standard(item));
        let Some(cost) = sold.or((owned || on).then_some(0)) else { continue };
        let state = if on {
            State::Fitted
        } else if owned && shop.for_good(kind) && stage < if graded.is_some() { best } else { fitted } {
            // (a part that stays on, with a higher stage over it; one that came off while the makers were on is owned)
            State::Under
        } else if owned {
            State::Owned
        } else {
            v.sale(shop.missing(c, item), cost)
        };
        // a part the car's data cannot fit is left out, with a line in the log
        let w = if matches!(state, State::Fitted | State::Under) {
            v.as_is()
        } else {
            match v.with(kind.id, shop.with_item(c, item, 1)) {
                Ok(x) => x,
                Err(e) => {
                    crate::race::log(&format!("gt auto: {}: {} left out: {e}", c.id, shop.name(item)));
                    continue;
                }
            }
        };
        let bodies = match c.gt2_code() {
            // (a car has its bodies from 1 on, with no gap)
            Some(_) if racing && !on => RACING_BODIES
                .map_while(|b| Some(shop.with(c, kind, b).ok()?.1.unwrap_or_else(|| c.id.clone())))
                .collect(),
            _ => Vec::new(),
        };
        let mine = c.parts.iter().find(|p| p.item() == Some(item)).filter(|_| state == State::Owned);
        rows.push(PartRow {
            key: key(kind, stage),
            name: stage_name(kind, stage, &plain),
            stage: stage_words(kind, stage).0,
            maker: "Standard".into(),
            col: stage,
            note: about(kind.id, stage).into(),
            state,
            price: cost,
            for_good: shop.for_good(kind),
            bodies,
            sell: mine.and_then(|p| v.g.part_quote(shop, v.car, p.id).ok()),
            ..v.row(w)
        });
    }
    Ok(())
}

/// The rows of one kind's graded parts: the car's own, those in the garage that fit it, then this period's stock; by
/// stage, Tuned, Works, then kits' pieces.
fn graded_rows(rows: &mut Vec<PartRow>, v: &View<'_>, kind: &'static str) -> Result<(), Refusal> {
    let (shop, c) = (v.shop, v.c);
    let barred = kinds::barred(v, kind)?;
    let mut found: Vec<PartRow> = Vec::new();
    let mut row = |part: &Part, make: &Make, with: PartRow| {
        if with.state == State::Fitted {
            return found.push(with);
        }
        if let Some(why) = &barred {
            return found.push(kinds::blocked(v, why, with));
        }
        match v.with(kind, shop.with_part(c, part)) {
            Ok(w) => found.push(PartRow {
                changes: w.changes,
                curve: w.curve,
                figures: w.figures,
                limit: w.limit,
                off: w.off,
                ..with
            }),
            Err(e) => {
                let serial = serial(kind, part.stage, make).unwrap_or_default();
                crate::race::log(&format!("gt auto: {}: {serial} left out: {e}", c.id));
            }
        }
    };
    for (at, p, make) in v.g.graded_parts().filter(|(_, p, _)| p.kind == kind) {
        let here = at == At::Car(v.car);
        let state = if here && c.graded_on.contains(&p.id) { State::Fitted } else { State::Owned };
        let Some(mut r) = plain_row(v, p, make) else { continue };
        if !here {
            let on_it = matches!(at, At::Car(k) if v.g.cars[k].graded_on.contains(&p.id));
            // (one that its car's higher stage stands on counts as on it)
            if on_it || shop.price_under(c, p)?.is_none() || v.g.held_by(shop, at, p)?.is_some() {
                continue;
            }
            if let At::Car(k) = at
                && let Some(other) = v.rows.get(k)
            {
                r.note = format!("Left with the {}, not on it", other.name);
            }
        }
        r.sell = if state == State::Owned { v.g.part_quote(shop, v.car, p.id).ok() } else { None };
        r.state = match v.g.cannot_take(shop, c, p)? {
            // (weight reduction stage 2 wants stage 1 under it)
            Some(Refusal::Needs(n)) if state == State::Owned => State::Blocked(format!("Needs {} first.", small(&n))),
            _ => state,
        };
        if r.state == State::Owned {
            (r.needs, r.state) = v.climb(p, r.state)?;
            if let Some(on) = v.g.held_by(shop, at, p)? {
                r.note = format!("{} on the car needs it", v.g.held_text(shop, at, on));
            }
        }
        row(p, make, r);
    }
    for s in v.stock.iter().filter(|s| s.kind == kind) {
        let part = Part { make: Some(s.make.clone()), ..Part::blank(kind, s.stage) };
        let Some(under) = shop.price_under(c, &part)? else { continue };
        let cost = career::parts::price(under, &s.make);
        let Some(r) = plain_row(v, &part, &s.make) else { continue };
        let needs = part.base().and_then(|i| shop.missing(c, i)).filter(|_| s.make.kit.is_none());
        let key = PartKey { which: Which::Stock(r.serial.clone()), ..r.key };
        let under = needs.is_some();
        let (needs, state) = v.climb(&part, v.sale(needs, cost))?;
        // (with the vendors: a recording from before them has every stage in its list)
        let later = v.shop.vendors() && (under || !needs.is_empty());
        let (note, state) = match state {
            _ if s.make.one_off.is_none() => (r.note, state),
            State::Blocked(why) => (r.note, State::Blocked(format!("{why} {}", gone_in(v.g)))),
            state => (last_days(v.g), state),
        };
        row(&part, &s.make, PartRow { key, state, needs, later, price: cost, note, ..r });
    }
    found.sort_by_key(|r| (r.key.stage, r.grade as u8));
    rows.extend(found);
    Ok(())
}

fn key(kind: &ShopKind, stage: u8) -> PartKey {
    PartKey {
        kind: kind.id.into(),
        stage,
        which: Which::Standard,
    }
}

fn set_tabs(shop: &Shop, on: &Rows<'_>, t: &Tune, c: &OwnedCar, u: Units) -> Result<Vec<SetTab>, Refusal> {
    let one_damper = on.read(t, Setting::DamperRebound)?.is_empty();
    // (the ranges without what the graded parts opened)
    let plain = on.with_ranges(Ranges::default());
    TABS.iter()
        .map(|(name, axles, settings, empty, opened_by)| {
            let mut rows = Vec::new();
            for (n, &s) in Setting::ALL.iter().enumerate().filter(|(_, s)| settings.contains(s)) {
                let got = on.read(t, s)?;
                let (name, help) = setting_text(s, one_damper);
                let (art, kinds) = setting_art(s, one_damper);
                let grade = kinds.iter().find_map(|k| c.graded_of(k)).map(|p| shown_grade(p.grade()));
                let ends = if grade.is_some() { plain.read(t, s)? } else { Vec::new() };
                let mut reset = *t;
                on.reset(&mut reset, s)?;
                if s == Setting::Tcs {
                    shop.start_traction(on, &mut reset)?;
                }
                let came = on.read(&reset, s)?;
                let cell = |r: &cardb::settings::Row| {
                    let came = came.iter().find(|x| x.at == r.at).map_or(r.value, |x| x.value);
                    let ends = ends.iter().find(|x| x.at == r.at).filter(|x| x.min > r.min || x.max < r.max);
                    Cell {
                        at: r.at,
                        text: value_text(s, r.value, u),
                        value: r.value,
                        min: r.min,
                        max: r.max,
                        least: value_text(s, r.min, u),
                        most: value_text(s, r.max, u),
                        came,
                        came_text: value_text(s, came, u),
                        wider: ends.zip(grade).map(|(x, g)| (x.min, x.max, g)),
                    }
                };
                if s == Setting::Gears {
                    // a line each: the gears, then the final drive
                    let last = got.len().saturating_sub(1);
                    rows.extend(got.iter().enumerate().map(|(k, r)| SetRow {
                        setting: n as u8,
                        art,
                        name: if k == last { "Final drive".into() } else { format!("Gear {}", k + 1) },
                        cells: vec![cell(r)],
                        help: help.into(),
                    }));
                } else if !got.is_empty() {
                    rows.push(SetRow {
                        setting: n as u8,
                        art,
                        name: name.into(),
                        cells: got.iter().map(cell).collect(),
                        help: help.into(),
                    });
                }
            }
            if rows.iter().any(|r| r.setting == 9) {
                // the auto setting first: it fills the gears
                rows.sort_by_key(|r| r.setting != 9);
            }
            Ok(SetTab {
                name: (*name).into(),
                axles: *axles && rows.iter().any(|r| r.cells.len() > 1),
                rows,
                empty: (*empty).into(),
                opened_by: (*opened_by).into(),
            })
        })
        .collect()
}

/// The power in each gear against the speed, up to the rev limit (empty on a gearbox that cannot be set).
fn gear_chart(on: &Rows<'_>, t: &Tune, p: &ShownPower, u: Units) -> Result<GearChart, Refusal> {
    let rows = on.read(t, Setting::Gears)?;
    let Some((last, gears)) = rows.split_last() else {
        return Ok(GearChart::default());
    };
    let size = on.fitted(t)?.tire_size[1];
    let (per, unit) = match u {
        Units::Metric => (1.0, "km/h"),
        Units::Us => (1.609_344, "mph"),
    };
    let speed = |rpm: f64, ratio: i32| {
        let total = f64::from(ratio) / 1000.0 * f64::from(last.value) / 1000.0;
        if total > 0.0 { speed_kmh(rpm, total, &size) / per } else { 0.0 }
    };
    let limit = f64::from(p.rev_limit);
    let points: Vec<(f64, f64)> = p
        .rpm
        .iter()
        .zip(&p.ps_at)
        .filter_map(|(&r, ps)| Some((f64::from(r), disc_ps_w(f64::from((*ps)?)))))
        .filter(|(r, _)| *r <= limit)
        .collect();
    let top = gears.last().map_or(0.0, |g| speed(limit, g.value));
    Ok(GearChart {
        gears: gears
            .iter()
            .map(|g| points.iter().map(|&(r, w)| [speed(r, g.value) as f32, w as f32]).collect())
            .collect(),
        unit: unit.into(),
        note: format!("Top gear to {top:.0} {unit}"),
    })
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The log's line.
    pub said: String,
    /// The player's note, when the page does not show it itself.
    pub note: Option<String>,
    /// A part changed (the page's parts are worked out again), or only settings or presets.
    pub parts: bool,
}

impl Garage {
    /// The name of the part `id` when it is an exclusive.
    fn exclusive_name(&self, id: u32) -> Option<String> {
        let (_, p) = self.part(id)?;
        Some(career::parts::exclusive::named(&p.kind, p.make.as_ref()?)?.1.name.into())
    }

    /// Does page action `o` on the desk's car. A refused one changes nothing.
    pub fn gtauto(&mut self, shop: &Shop, d: &Desk, o: &Outcome) -> Result<Option<Done>, Refusal> {
        let car = d.car;
        if let Some(done) = self.kind_action(shop, car, o)? {
            return Ok(Some(done));
        }
        let c = self.cars.get(car).ok_or(Refusal::NoCar)?;
        let done = |said: String, note: Option<String>, parts: bool| Ok(Some(Done { said, note, parts }));
        let item = |k: &PartKey| Item::of(&k.kind, k.stage).ok_or_else(|| Refusal::NotOffered(k.kind.clone()));
        match o {
            Outcome::Stay | Outcome::Leave | Outcome::Space | Outcome::Run(_) => Ok(None),
            Outcome::Buy { key, fit, body } => {
                let item = item(key)?;
                let how = if *fit { Buy::Fit } else { Buy::Only };
                let price = match &key.which {
                    Which::Stock(serial) => self.buy_graded(shop, car, serial, how)?,
                    _ => self.buy_part(shop, car, item, how, *body)?,
                };
                let name = stage_name(item.kind(), item.stage(), &shop.kind_name(item.kind()));
                let fitted = *fit || shop.for_good(item.kind());
                let what = if fitted { "Bought and fitted" } else { "Bought" };
                done(
                    format!("{} bought for {price} Cr., fitted {fitted}", said(key)),
                    Some(format!("{what} {}", small(&name))),
                    true,
                )
            }
            Outcome::Fit(key) => {
                let kind = kind_of(&key.kind).ok_or_else(|| Refusal::NotOffered(key.kind.clone()))?;
                match key.which {
                    Which::Owned(id) => {
                        self.move_part(shop, car, id)?;
                        self.fit_graded(shop, car, id)?;
                    }
                    _ if key.stage == 0 => self.fit_stock(shop, car, kind)?,
                    _ => self.fit_part(shop, car, item(key)?)?,
                }
                let name = match key.which {
                    Which::Owned(id) => self.exclusive_name(id),
                    _ => None,
                };
                let name = name.unwrap_or_else(|| small(&stage_name(kind, key.stage, &shop.kind_name(kind))));
                let told = format!("Fitted {name}");
                done(format!("{} fitted", said(key)), Some(told), true)
            }
            Outcome::Sell(key) => {
                let item = item(key)?;
                let id = match key.which {
                    Which::Owned(id) => Some(id),
                    _ => c.parts.iter().find(|p| p.item() == Some(item)).map(|p| p.id),
                };
                let id = id.ok_or_else(|| Refusal::NotOwned(shop.name(item)))?;
                let name = self.exclusive_name(id);
                let get = self.sell_part(shop, car, id)?;
                let name = name
                    .unwrap_or_else(|| small(&stage_name(item.kind(), item.stage(), &shop.kind_name(item.kind()))));
                let got = menu::dealers::buy::credits_text(get);
                done(format!("{} sold for {get} Cr.", said(key)), Some(format!("Sold {name} for {got}")), true)
            }
            Outcome::Wheel(id) => {
                let price = self.buy_wheel(shop, car, *id)?;
                let (what, told) = match id {
                    0 => ("stock".to_string(), "The original wheels are back on".to_string()),
                    _ => (wheels::text(*id), format!("Bought and fitted {}", wheels::text(*id))),
                };
                done(format!("wheels {what} fitted for {price} Cr."), Some(told), true)
            }
            Outcome::Step { setting, at, by } => {
                let s = setting_of(*setting)?;
                let mut w = shop.work(c)?;
                let on = w.rows(shop, c)?;
                let mut t = w.tune;
                let row = on.read(&t, s)?.into_iter().find(|r| r.at == *at);
                let Some(row) = row else { return Ok(None) };
                on.write(&mut t, s, *at, row.value.saturating_add(*by))?;
                if t == w.tune {
                    return Ok(None);
                }
                w.tune = t;
                self.cars[car].setup = Some(setup::encode(&w.tune));
                done(format!("{s:?} {at} by {by}"), None, false)
            }
            Outcome::Reset(which) => {
                let w = shop.work(c)?;
                let on = w.rows(shop, c)?;
                let mut t = w.tune;
                // (those of the new kinds' parts are not in the set-up block)
                let (kinds, gt2s): (Vec<u8>, Vec<u8>) = which.iter().partition(|n| kinds::dial(**n, 0).is_some());
                for n in gt2s {
                    let s = setting_of(n)?;
                    on.reset(&mut t, s)?;
                    if s == Setting::Tcs {
                        shop.start_traction(&on, &mut t)?;
                    }
                    // (GT2 leaves the gears as they were; here the auto setting always says what the gears are)
                    if let Some(r) = on.read(&t, s)?.first().filter(|_| s == Setting::AutoGear) {
                        on.write(&mut t, s, 0, r.value)?;
                    }
                }
                self.cars[car].setup = Some(setup::encode(&t));
                kinds.into_iter().for_each(|n| kinds::reset(&mut self.cars[car], n));
                done(format!("reset {which:?}"), None, false)
            }
            Outcome::Revert => {
                let w = shop.work(c)?;
                let mut t = w.tune;
                w.rows(shop, c)?.take(&mut t, &d.entered, &Setting::ALL)?;
                self.cars[car].setup = Some(setup::encode(&t));
                self.cars[car].dials_back(&d.dials.0, &d.dials.1);
                done("settings back to how they were".into(), Some("Settings are back to how they were.".into()), false)
            }
            Outcome::Save(k) => {
                let b = shop.setup(c)?;
                let slot = self.cars[car].presets.get_mut(*k).ok_or(Refusal::Data(format!("no preset {k}")))?;
                *slot = Some(b);
                done(format!("preset {} saved", k + 1), Some(format!("Preset {} saved.", k + 1)), false)
            }
            Outcome::Clear(k) => {
                let slot = self.cars[car].presets.get_mut(*k).ok_or(Refusal::Data(format!("no preset {k}")))?;
                *slot = None;
                done(format!("preset {} cleared", k + 1), Some(format!("Preset {} cleared.", k + 1)), false)
            }
            Outcome::Load(k) => {
                let b: [u8; SETUP_SIZE] =
                    c.presets.get(*k).copied().flatten().ok_or(Refusal::Data(format!("no preset {k}")))?;
                let from = setup::decode(&b);
                let w = shop.work(c)?;
                let on = w.rows(shop, c)?;
                // what the preset set: the settings that were open on its own parts
                let made = shop.work_on(c, Some(from))?;
                let then = made.rows(shop, c)?;
                let was_open = |s: &Setting| then.read(&made.tune, *s).is_ok_and(|r| !r.is_empty());
                let had: Vec<Setting> = Setting::ALL.into_iter().filter(was_open).collect();
                let mut t = w.tune;
                let off = on.take(&mut t, &from, &had)?;
                // (a setting neither set-up has open says nothing)
                let one = on.read(&t, Setting::DamperRebound)?.is_empty();
                let off: Vec<&str> = off
                    .into_iter()
                    .filter(|s| on.read(&t, *s).is_ok_and(|r| !r.is_empty()))
                    .map(|s| setting_text(s, one).0)
                    .collect();
                self.cars[car].setup = Some(setup::encode(&t));
                let note = if off.is_empty() {
                    format!("Preset {} loaded.", k + 1)
                } else {
                    format!("Preset {} loaded. Not as saved, the parts differ: {}.", k + 1, off.join(", "))
                };
                done(format!("preset {} loaded, changed {off:?}", k + 1), Some(note), false)
            }
        }
    }
}

/// A part in the log's words.
fn said(k: &PartKey) -> String {
    match &k.which {
        Which::Standard => format!("{} {}", k.kind, k.stage),
        Which::Owned(id) => format!("{} {} #{id}", k.kind, k.stage),
        Which::Stock(serial) => format!("{} {} {serial}", k.kind, k.stage),
    }
}

fn setting_of(n: u8) -> Result<Setting, Refusal> {
    Setting::ALL
        .get(usize::from(n))
        .copied()
        .ok_or_else(|| Refusal::Data(format!("no setting {n}")))
}

#[cfg(test)]
mod tests;
