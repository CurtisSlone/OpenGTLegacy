//! Set-up shared by the physics test programs: where the installed data is, GT2's car codes, a race of six and
//! one tick of a race.
//!
//! Each test program uses a part of it.

#![allow(dead_code)]

use std::path::PathBuf;

use course::course::Course;
use course::present::{PresentOptions, present};
use classic_core::units::Classic;
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::course::Physics;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};
use profile_classic::world::World;
use race::field::Level;

/// The path in the environment variable `name`, or `default` under the home folder.
pub fn var(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(default))
}

/// The folder holding the installed OVol roots (`gt1` to `gt4`): `GTL_OVOL_ROOT`.
pub fn root() -> PathBuf {
    var("GTL_OVOL_ROOT", ".cache/gt-legacy/ovol")
}

/// The installed GT2 volume under [`root`] and GT2's data read from it.
pub fn installs() -> (Ovol, ClassicData) {
    let gt2 = Ovol::open(&root().join("gt2")).expect("GT2");
    let data = ClassicData::read(&gt2).map_err(|e| e.0).expect("GT2's data");
    (gt2, data)
}

/// The IDs of every record of `kind` in `o`, sorted, each once.
pub fn ids(o: &Ovol, kind: Kind) -> Vec<String> {
    let mut v = Vec::new();
    for (_, vol) in &o.volumes {
        for i in 0..vol.index.len() {
            let r = vol.index.row(i);
            if r.kind == kind.tag() {
                v.push(vol.index.id(r.id).to_string());
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// GT2's 5-character car code as its number (`c-30n`: 6 bits a character). Panics on a character no code has.
pub fn car_code(s: &str) -> u32 {
    const A: &[u8] = b"-0123456789abcdefghijklmnopqrstuvwxyz";
    s.bytes().fold(0, |c, b| {
        (c << 6) | A.iter().position(|&x| x == b).expect("a code character") as u32
    })
}

/// A GT2 car's number and stock set-up from its 5-character code.
pub fn gt2_stock(data: &ClassicData, code: &str) -> Result<(u32, cardb::tune::Tune), String> {
    let code = cardb::ids::CarId::from_code(code).ok_or_else(|| "not a GT2 car code".to_string())?.0;
    let row = cardb::build::car_row(&data.cars, code).map_err(|e| e.to_string())?;
    let tune = cardb::build::stock_setup(&data.cars, row).map_err(|e| e.to_string())?;
    Ok((code, tune))
}

/// A course to race on.
pub struct Road {
    pub course: Course,
    /// An imported course: whether it needs wide math. None: one of GT2's own.
    pub wide: Option<bool>,
    /// An imported course has lines for the computer's cars. True for GT2's own.
    pub ai: bool,
}

/// Course `id`: an imported one (`gt1-`, `gt3-`, `gt4-` and its name) presented with the default options from its
/// title's root under [`root`], or one of GT2's own by its file's name from `gt2`.
pub fn road(gt2: &Ovol, id: &str) -> Result<Road, String> {
    match id.split_once('-').filter(|(t, _)| t.starts_with("gt")) {
        Some((t, _)) => {
            let o = Ovol::open(&root().join(t)).map_err(|e| format!("{t}: {e}"))?;
            let key = Key { id: id.into(), kind: Kind::Physics.tag(), sub: 0 };
            let p = o.read_record::<Physics>(&key).ok_or("no record")?.map_err(|e| format!("{e:?}"))?;
            let pr = present(&p, &PresentOptions::default()).map_err(|e| format!("{e:?}"))?;
            Ok(Road { course: pr.course, wide: Some(pr.wide), ai: pr.ai_lines.ai })
        }
        None => Ok(Road { course: load::read_course(gt2, id).map_err(|e| e.0)?, wide: None, ai: true }),
    }
}

/// Arcade's race of six on `road` (course `id`) over `laps` laps: the player in GT2's car `t2t1n` on its stock
/// set-up, level Normal. An imported course gets the game's own computer driver.
pub fn race_of_six(data: &ClassicData, road: &Road, id: &str, laps: u8) -> Result<World<Classic>, String> {
    let car = car_code("t2t1n");
    let row = cardb::build::car_row(&data.cars, car).expect("a car");
    let tune = cardb::build::stock_setup(&data.cars, row).expect("its set-up");
    let mut b = data.free_drive_tuned(car, car, &tune, id, RaceOptions::default(), 0).expect("the player's car");
    let player = b.entries.swap_remove(0);
    let class = data.player_class(&player);
    let race = data.arcade_race(player, id, Level::Normal, class, laps, 1, RaceOptions::default());
    (b, _) = race.map_err(|e| e.0)?;
    b.wide_math = road.wide.unwrap_or(false);
    b.own_ai = road.wide.is_some();
    load::build_world(&data.tables, &road.course, &b).map_err(|e| e.0)
}

/// Frames with no input until one of GT2's ticks ran. False when the race is over. Panics after 8 frames
/// without a tick.
pub fn tick(r: &mut Runner, w: &mut World<Classic>) -> bool {
    for _ in 0..8 {
        let s = r.frame(w, FrameRecord::default());
        if s.done {
            return false;
        }
        if s.outcome.ticked {
            return true;
        }
    }
    panic!("no tick in 8 frames");
}
