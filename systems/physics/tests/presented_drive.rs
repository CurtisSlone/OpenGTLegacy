//! A GT2 car on imported courses. One GT1, one GT3 and one GT4 course (the GT4 one far enough for wide math)
//! presented as the race's course ([`course::present::present`], default options), built with
//! [`load::build_world`] (`wide_math` from the presentation) and driven by a GT2 car on the game's free drive set-up
//! on classic and on modern physics: 600 ticks of throttle and a slow left and right steering sweep, and 1,500 ticks
//! of throttle with no steering (straight on into the walls at the first corner; the car must meet a wall).
//!
//! Every tick: the car's state has no NaN (modern's own state too) and the road is under the car (the course's probe
//! finds a face) unless a wall holds it. A miss with road within 2 m counts as a crack between the presented road's
//! faces (GT2's
//! probe keeps the last height there), not as off the road. The counts per course are printed.
//!
//! `cargo test --release -p physics --test presented_drive -- --ignored --nocapture`. `GT2_INSTALLED`: the installed
//! GT2 OVol (default `~/.cache/gt-legacy/ovol/gt2`); `GTL_OVOL_ROOT`: the folder holding the `gt1`, `gt3` and `gt4`
//! OVols (default `~/.cache/gt-legacy/ovol`). Read only.

use physics::RaceParts;

use course::present::{PresentOptions, present};
use course::track::{Track, WholeCourse};
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::course::Physics;
use modern_core::state::ModernPhysics;
use profile_classic::input::PadCommand;
use profile_classic::load::{self, ClassicData, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};

mod common;
use common::{car_code, var};

const TICKS: u32 = 600;
const STRAIGHT_TICKS: u32 = 1500;

struct Drive {
    ticks: u32,
    on_road: u32,
    held_by_wall: u32,
    in_crack: u32,
    wall_ticks: u32,
    end_kmh: f64,
    off_road: u32,
    nan: u32,
    max_kmh: f64,
    travel_m: f64,
}

fn drive(data: &ClassicData, id: &str, p: &Physics, modern: bool, straight: bool) -> Drive {
    let pr = present(p, &PresentOptions::default()).expect("the presented course");
    let track = WholeCourse::new(&pr);
    let car = car_code("t2t1n");
    let row = cardb::build::car_row(&data.cars, car).expect("a GT mode car");
    let tune = cardb::build::stock_setup(&data.cars, row).expect("a stock tune");
    let mut b = data
        .free_drive_tuned(car, car, &tune, id, RaceOptions::default(), 0)
        .expect("the free drive");
    b.wide_math = pr.wide;
    let mut w = load::build_world(&data.tables, &pr.course, &b).expect("the world");
    assert_eq!(w.race.wide_math, pr.wide);
    if modern {
        modern_core::state::select(&mut w, Some(ModernPhysics::new(120, 0)));
    }
    let mut r = Runner::new();
    let mut d = Drive {
        ticks: 0,
        on_road: 0,
        held_by_wall: 0,
        in_crack: 0,
        wall_ticks: 0,
        end_kmh: 0.0,
        off_road: 0,
        nan: 0,
        max_kmh: 0.0,
        travel_m: 0.0,
    };
    let (mut hint, mut start) = (0u16, None);
    let want = if straight { STRAIGHT_TICKS } else { TICKS };
    for _ in 0..want * 8 {
        // throttle (button 0x04) and analog steering: a sweep of +-24 steps around the center, 8 s a period; `straight`:
        // no steering (straight on past the first corner, into the walls)
        let s = if straight {
            0.0
        } else {
            (f64::from(d.ticks) * std::f64::consts::TAU / 240.0).sin()
        };
        let st = r.frame(
            &mut w,
            FrameRecord {
                command: PadCommand {
                    flags: 1,
                    buttons: 0x04,
                    steer: (128.0 + 24.0 * s).round() as u8,
                    ..Default::default()
                },
                race_held: 0,
            },
        );
        if !st.outcome.ticked || w.race.hold.holding() {
            continue;
        }
        d.ticks += 1;
        let body = &w.cars.body.rows[0];
        let pos = [body.position.x, body.position.y, body.position.z].map(|v| f64::from(v.0) / 4096.0);
        let modern_ok = w
            .race
            .modern()
            .and_then(|m| m.cars.first())
            .is_none_or(|c| c.pos.iter().chain(&c.vel).all(|v| v.is_finite()));
        if !modern_ok {
            d.nan += 1;
        }
        d.end_kmh = f64::from(body.speed.0) / 4096.0 * 3.6;
        d.max_kmh = d.max_kmh.max(d.end_kmh);
        if w.cars.contacts.rows[0].wall {
            d.wall_ticks += 1;
        }
        let s0 = *start.get_or_insert(pos);
        d.travel_m = d
            .travel_m
            .max(((pos[0] - s0[0]).powi(2) + (pos[1] - s0[1]).powi(2)).sqrt());
        match track.probe(hint, pos) {
            Some(g) => {
                hint = g.section;
                d.on_road += 1;
            }
            None if w.cars.contacts.rows[0].wall => d.held_by_wall += 1,
            None => {
                // a miss with road faces within 2 m: a crack between the presented road's faces
                let near = (0..8).any(|k| {
                    let a = f64::from(k) * std::f64::consts::FRAC_PI_4;
                    track
                        .probe(hint, [pos[0] + 2.0 * a.cos(), pos[1] + 2.0 * a.sin(), pos[2]])
                        .is_some()
                });
                if near {
                    d.in_crack += 1;
                } else {
                    d.off_road += 1;
                }
            }
        }
        if d.ticks == want || st.done {
            break;
        }
    }
    println!(
        "{id:<20} {:<7} {:<8} wide {:<5} ticks {} on road {} held by a wall {} in a crack {} off road {} nan {} at a wall {} top {:.0} km/h end {:.0} km/h, {:.0} m from the start",
        if modern { "modern" } else { "classic" },
        if straight { "straight" } else { "sweep" },
        pr.wide,
        d.ticks,
        d.on_road,
        d.held_by_wall,
        d.in_crack,
        d.off_road,
        d.nan,
        d.wall_ticks,
        d.max_kmh,
        d.end_kmh,
        d.travel_m
    );
    d
}

#[test]
#[ignore = "needs the installed GT2 OVol and GT_Legacy's GT1, GT3 and GT4 OVols"]
fn a_gt2_car_drives_presented_courses() {
    let gt2 = Ovol::open(&var("GT2_INSTALLED", ".cache/gt-legacy/ovol/gt2")).expect("the installed GT2 OVol");
    let data = ClassicData::read(&gt2).expect("GT2's classic records");
    let root = var("GTL_OVOL_ROOT", ".cache/gt-legacy/ovol");
    let mut bad = Vec::new();
    for (title, id) in [
        ("gt1", "gt1-highway"),
        ("gt3", "gt3-laguna"),
        ("gt4", "gt4-nurburgring"),
    ] {
        let o = Ovol::open(&root.join(title)).expect("the title's OVol");
        let key = Key {
            id: id.to_string(),
            kind: Kind::Physics.tag(),
            sub: 0,
        };
        let p: Physics = o
            .read_record(&key)
            .expect("the course's Physics record")
            .expect("a readable Physics record");
        for (modern, straight) in [(false, false), (true, false), (false, true), (true, true)] {
            let d = drive(&data, id, &p, modern, straight);
            let name = match (modern, straight) {
                (false, false) => "classic sweep",
                (true, false) => "modern sweep",
                (false, true) => "classic straight",
                (true, true) => "modern straight",
            };
            if d.ticks < if straight { STRAIGHT_TICKS } else { TICKS } {
                bad.push(format!("{id} {name}: {} ticks", d.ticks));
            }
            if d.nan > 0 {
                bad.push(format!("{id} {name}: {} ticks with NaN", d.nan));
            }
            if d.off_road > 0 {
                bad.push(format!(
                    "{id} {name}: {} ticks off the road and not at a wall",
                    d.off_road
                ));
            }
            if straight && d.wall_ticks == 0 {
                bad.push(format!("{id} {name}: never at a wall"));
            }
            if !straight && d.travel_m < 100.0 {
                bad.push(format!("{id} {name}: {:.0} m from the start", d.travel_m));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
