//! The kinds of part GT2 never sold on GT Auto's pages: their slots, their rows and their
//! settings. The rules are the garage's ([`crate::garage::kinds`]).

use career::parts::Effect;
use career::parts::kinds::{DIALS, Dial, KINDS, NewKind, find, is};
use menu::gtauto::{Cell, Kind, Off, Outcome, PartKey, PartRow, SetRow, SetTab, State, Which};

use super::{Done, View, With, graded_rows, plain_row, said, small};
use crate::garage::shop::{Buy, Refusal, Shop, Work};
use crate::garage::{Garage, OwnedCar, kinds::stage_name};

/// The slots with these kinds among them: a column of the chassis, one of the drivetrain, one of the engine.
pub(super) const SLOTS: [&str; 34] = [
    "suspension",
    "anti_roll_bars",
    "brakes",
    "brake_controller",
    "tires",
    menu::gtauto::wheels::KIND,
    "light_wheels",
    "weight_reduction",
    "ballast",
    "wing",
    "underbody",
    "transmission",
    "final_drive",
    "clutch",
    "driveshaft",
    "flywheel",
    "lsd",
    "racing_modification",
    "asc",
    "tcs",
    "computer",
    "na_tune",
    "port_polish",
    "engine_balance",
    "displacement",
    "camshafts",
    "torque_camshafts",
    "rev_limiter",
    "air_intake",
    "exhaust_manifold",
    "muffler",
    "turbo",
    "intercooler",
    "supercharger",
];

/// The kinds that join a category of the Shop.
pub(super) fn joins(category: &str) -> &'static [&'static str] {
    match category {
        "engine" => &["camshafts", "torque_camshafts", "air_intake", "exhaust_manifold", "rev_limiter"],
        "drivetrain" => &["final_drive"],
        "turbo" => &["supercharger"],
        "suspension" => &["anti_roll_bars"],
        "tires" => &["light_wheels"],
        "others" => &["wing", "underbody", "ballast"],
        _ => &[],
    }
}

/// What a kind is for, and what it costs the car, in a few words.
pub(super) fn about(kind: &str) -> &'static str {
    match kind {
        "air_intake" => "Quicker response, a little less at low revs",
        "exhaust_manifold" => "Power comes sooner, a little less at high revs",
        "camshafts" => "Power at high revs, less at low revs",
        "torque_camshafts" => "Torque at low revs, less at high revs, a lower redline",
        "rev_limiter" => "Sets the redline. The automatic shifts sooner with a lower one",
        "supercharger" => "Torque at every engine speed, slower response, more weight",
        "final_drive" => "Shorter or longer gears: pull against top speed",
        "light_wheels" => "Less weight at the wheels",
        "anti_roll_bars" => "Less roll, each end set on its own",
        "ballast" => "50 kg to put where you want it, more weight to move",
        "wing" => "Grip at the rear at speed, more drag. The car looks the same",
        "underbody" => "Grip at both ends at speed, some weight. The car looks the same",
        _ => "",
    }
}

fn low(k: &NewKind) -> String {
    k.name.to_lowercase()
}

/// `kind`'s name at `stage`, and the stage's own word.
pub(super) fn names(k: &NewKind, stage: u8) -> (String, String) {
    (stage_name(k, stage), if k.stages() > 1 { format!("Stage {stage}") } else { String::new() })
}

/// One kind's parts for the car: none on, then the owned ones and the stock.
pub(super) fn part_kind(v: &View<'_>, k: &'static NewKind) -> Result<Kind, Refusal> {
    let on = v.c.graded_of(k.id).is_some();
    let w = if on { v.with(k.id, v.shop.without_kind(v.c, k.id).map(|w| (w, None)))? } else { v.as_is() };
    let came = matches!(k.id, "air_intake" | "exhaust_manifold" | "camshafts" | "rev_limiter" | "final_drive" | "light_wheels" | "anti_roll_bars");
    let mut rows = vec![PartRow {
        key: PartKey { kind: k.id.into(), stage: 0, which: Which::Standard },
        name: if came { format!("Original {}", low(k)) } else { format!("No {}", low(k)) },
        note: about(k.id).into(),
        state: if on { State::Owned } else { State::Fitted },
        ..v.row(w)
    }];
    graded_rows(&mut rows, v, k.id)?;
    let word = |s: u8| match s {
        0 if came => "Original".to_string(),
        0 => "None".into(),
        s if k.stages() > 1 => format!("Stage {s}"),
        _ => "Upgrade".into(),
    };
    let stages = (0..=k.stages()).filter(|s| *s == 0 || rows.iter().any(|r| r.col == *s)).map(|s| (s, word(s))).collect();
    Ok(Kind { id: k.id.into(), name: k.name.into(), offered: rows.len() > 1, stages, rows })
}

/// The parts of these kinds that come off with `w` on, but for `kind`'s own.
pub(super) fn off(v: &View<'_>, kind: &str, w: &Work) -> Vec<Off> {
    let gone = |k: &&NewKind| k.id != kind && v.c.graded_of(k.id).is_some_and(|p| !w.others.contains(&p.id));
    let say = |k: &NewKind| {
        let p = v.c.graded_of(k.id)?;
        let r = plain_row(v, p, p.make.as_ref()?)?;
        Some(Off { kind: k.id.into(), stage: p.stage, name: r.name, maker: r.maker, grade: r.grade })
    };
    KINDS.iter().filter(gone).filter_map(say).collect()
}

/// The first of these settings' numbers on the page (GT2's are below).
const FIRST: u8 = 100;

/// The tab a setting is in: GT2's of the same thing.
fn tab_of(d: &Dial) -> usize {
    match d.kind {
        "final_drive" | "rev_limiter" => super::GEAR_TAB,
        "wing" => 3,
        _ => 0,
    }
}

/// What step `s` of `d` is, in words. `fin`: the gearbox's own final drive, in thousandths.
fn step_text(c: &OwnedCar, d: &Dial, s: i8, fin: i32) -> String {
    let Some(m) = c.graded_of(d.kind).and_then(|p| p.make.as_ref()) else { return String::new() };
    let own = |e: Effect| m.mods.iter().flat_map(|m| &m.effects).filter(|x| x.0 == e).map(|x| x.1).sum::<i32>();
    let with = |e: Effect| own(e) + d.effects(m, s).iter().filter(|x| x.0 == e).map(|x| x.1).sum::<i32>();
    match (d.kind, d.at) {
        ("final_drive", _) => format!("{:.3}", f64::from(fin) / 1000.0 * (1.0 + f64::from(with(Effect::FinalDrive)) / 10_000.0)),
        ("rev_limiter", _) => format!("{:+} rpm", with(Effect::Limiter)),
        ("anti_roll_bars", 0) => format!("{:+.0}%", f64::from(with(Effect::FrontRoll)) / 100.0),
        ("anti_roll_bars", _) => format!("{:+.0}%", f64::from(with(Effect::RearRoll)) / 100.0),
        ("ballast", _) => ["Rear", "Rear mid", "Middle", "Front mid", "Front"]
            .get(usize::from(s.unsigned_abs()))
            .copied()
            .unwrap_or_default()
            .into(),
        _ => format!("{:.2}", f64::from(with(Effect::RearDownforce)) / 10_000.0),
    }
}

/// Adds the settings of these kinds' parts on car `c` to GT2's `tabs`: a line a kind.
pub(super) fn add_settings(tabs: &mut [SetTab], c: &OwnedCar, fin: i32) {
    for (n, d) in DIALS.iter().enumerate().filter(|(_, d)| d.at == 0) {
        let Some((_, steps)) = c.dials_on(d.kind) else { continue };
        let Some(tab) = tabs.get_mut(tab_of(d)) else { continue };
        let (art, name, help) = match d.kind {
            "final_drive" => ("gears", "Final drive", "Higher numbers pull harder, lower numbers go faster."),
            "rev_limiter" => ("gears", "Rev limit", "Against the engine's own. Set it just past the power peak and the automatic shifts there."),
            "anti_roll_bars" => (
                "stabilizer",
                "Anti-roll bars",
                "Against the car's own. The stiffer end lets go sooner: more front understeers, more rear oversteers.",
            ),
            "ballast" => ("ride_height", "Ballast place", "Moves the car's weight toward that end."),
            _ => ("downforce", "Wing angle", "More grip at the rear at speed, a lower top speed."),
        };
        let cell = |d: &Dial| {
            let text = |s: i8| step_text(c, d, s, fin);
            let v = steps[d.at.min(1)];
            Cell {
                at: d.at as u8,
                text: text(v),
                value: v.into(),
                min: d.range.0.into(),
                max: d.range.1.into(),
                least: text(d.range.0),
                most: text(d.range.1),
                came: 0,
                came_text: text(0),
                wider: None,
            }
        };
        tab.rows.push(SetRow {
            setting: FIRST + n as u8,
            art,
            name: name.into(),
            cells: DIALS.iter().filter(|x| x.kind == d.kind).map(cell).collect(),
            help: help.into(),
        });
        tab.axles |= d.kind == "anti_roll_bars";
    }
}

/// The setting a page's number names, when it is one of these kinds'.
pub(super) fn dial(setting: u8, at: u8) -> Option<&'static Dial> {
    let first = DIALS.get(usize::from(setting.checked_sub(FIRST)?))?;
    DIALS.iter().find(|d| d.kind == first.kind && d.at == usize::from(at))
}

/// Puts the settings `setting` back as the part came.
pub(super) fn reset(c: &mut OwnedCar, setting: u8) {
    for d in (0..2).filter_map(|at| dial(setting, at)) {
        c.set_dial(d, 0);
    }
}

/// The kind a page action is about, when it is one of these.
fn kind_in(o: &Outcome) -> Option<(&PartKey, &'static NewKind)> {
    match o {
        Outcome::Buy { key, .. } | Outcome::Fit(key) | Outcome::Sell(key) => Some((key, find(&key.kind)?)),
        _ => None,
    }
}

impl Garage {
    /// Does a page action on a part of these kinds or a setting of one (None: it is about something else).
    pub(super) fn kind_action(&mut self, shop: &Shop, car: usize, o: &Outcome) -> Result<Option<Done>, Refusal> {
        if let Outcome::Step { setting, at, by } = o
            && let Some(d) = dial(*setting, *at)
        {
            let c = self.cars.get_mut(car).ok_or(Refusal::NoCar)?;
            let step = c.dials_on(d.kind).map_or(0, |(_, s)| i32::from(s[d.at.min(1)])).saturating_add(*by);
            c.set_dial(d, step.clamp(d.range.0.into(), d.range.1.into()) as i8);
            return Ok(Some(Done { said: format!("{} {at} by {by}", d.kind), note: None, parts: false }));
        }
        let Some((key, k)) = kind_in(o) else { return Ok(None) };
        let name = small(&stage_name(k, key.stage));
        let (did, told) = match (o, &key.which) {
            (Outcome::Buy { fit, .. }, Which::Stock(serial)) => {
                let price = self.buy_graded(shop, car, serial, if *fit { Buy::Fit } else { Buy::Only })?;
                let what = if *fit { "Bought and fitted" } else { "Bought" };
                (format!("bought for {price} Cr., fitted {fit}"), format!("{what} {name}"))
            }
            (Outcome::Fit(_), Which::Owned(id)) => {
                self.move_part(shop, car, *id)?;
                self.fit_graded(shop, car, *id)?;
                ("fitted".to_string(), format!("Fitted {name}"))
            }
            (Outcome::Fit(_), Which::Standard) if key.stage == 0 => {
                self.take_off(shop, car, k.id)?;
                ("taken off".to_string(), format!("Took the {} off", low(k)))
            }
            (Outcome::Sell(_), Which::Owned(id)) => {
                let get = self.sell_part(shop, car, *id)?;
                (format!("sold for {get} Cr."), format!("Sold {name} for {}", menu::dealers::buy::credits_text(get)))
            }
            _ => return Err(Refusal::NotOffered(shop.part_name(k.id, key.stage))),
        };
        Ok(Some(Done { said: format!("{} {did}", said(key)), note: Some(told), parts: true }))
    }
}

/// `w` as a row has it when a part of `kind` cannot go on the car: the car as it is.
pub(super) fn barred(v: &View<'_>, kind: &str) -> Result<Option<String>, Refusal> {
    if !is(kind) {
        return Ok(None);
    }
    Ok(v.shop.kind_barred(v.c, kind)?.map(|r| r.to_string()))
}

/// The row of a part that cannot go on (`why`).
pub(super) fn blocked(v: &View<'_>, why: &str, r: PartRow) -> PartRow {
    let With { changes, off, curve, figures, limit } = v.as_is();
    PartRow { state: State::Blocked(why.into()), changes, off, curve, figures, limit, ..r }
}

#[cfg(test)]
mod tests;
