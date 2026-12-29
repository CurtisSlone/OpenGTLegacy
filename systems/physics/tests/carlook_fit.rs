//! A measurement only: where an installed car's drawn tires sit against the road GT2's physics
//! puts it on. Off unless `CARLOOK=1`.
//!
//! For every `Car` record of the four installs: the car presented (GT1, GT3, GT4: `vehicle::Presenter`; GT2: its
//! stock tune), a free drive on GT2 seattle, standing 90 ticks after the hold; then, in the car's own frame (the
//! frame the race draw places the record in, `race_draw::RaceCar`), per wheel:
//!
//! * physics: the wheel center GT2 draws (`RenderPose::wheel_contacts`: y = the axle's reference stroke less the
//!   stroke) and the race tire's radius, so the road is at `place.y - radius` under that wheel;
//! * record: the wheel's stored center and radius (the record's `Wheel`; radius None: the wheel parts' meshes);
//! * gap = the record's tire bottom - the physics' tire bottom (positive: the drawn tire floats over the road);
//! * the record's lowest LOD 0 body point (wheel parts out) against the road under the car.
//!
//! Also the drawing as built: the seat (`vehicle::seat`, the body's move), the seated gap per axle (the
//! record's wheel centers moved with the body, against the physics tire: where the arches put the tire) and the
//! drawn tire's gap (imported wheels are drawn at the physics wheel center at the race tire's size).
//!
//! `CARLOOK=1 cargo test --release -p physics --test carlook_fit -- --ignored --nocapture`. `GTL_OVOL_ROOT` (default
//! `~/.cache/gt-legacy/ovol`), `CARLOOK_OUT` (default `~/.cache/gt-legacy/carlook/fit.tsv`).


use classic_core::units::Quantity;
use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::Car;
use ovol::models::records::mesh::Positions;
use profile_classic::load::{self, ClassicData, RaceBuild, RaceOptions};
use profile_classic::session::{FrameRecord, Runner};

mod common;
use common::{gt2_stock, ids, var};

const TITLES: [&str; 4] = ["gt1", "gt2", "gt3", "gt4"];

fn each(p: &Positions, mut f: impl FnMut([f32; 3])) {
    match p {
        Positions::F32(v) => v.iter().for_each(|q| f(*q)),
        Positions::Q16 { offset, scale, data } => data
            .iter()
            .for_each(|q| f(std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k])))),
    }
}

/// A part's position through its placement (origin and three columns).
fn placed(p: &ovol::models::records::model::Instance, q: [f32; 3]) -> [f32; 3] {
    let l = &p.linear;
    std::array::from_fn(|r| l[0][r] * q[0] + l[1][r] * q[1] + l[2][r] * q[2] + p.origin[r] as f32)
}

/// The record's facts: per place 0..3 its wheel center and radius (None radius: from its parts' meshes, the largest
/// distance from the center in y / z), and the lowest LOD 0 body point (wheel parts out), the body box's x and z.
struct Rec {
    wheels: [Option<([f32; 3], f32, bool)>; 4],
    body_low: f32,
    body_lo: [f32; 3],
    body_hi: [f32; 3],
    lift: Option<f64>,
}

fn rec_facts(car: &Car) -> Rec {
    let v = &car.visual;
    let wheel_parts: Vec<u32> = v.wheels.iter().flat_map(|w| w.parts.iter().copied()).collect();
    let mut wheels = [None; 4];
    for w in &v.wheels {
        if w.place >= 4 {
            continue;
        }
        let (r, from_mesh) = match w.radius_m {
            Some(r) => (r, false),
            None => {
                let mut r = 0f32;
                for &pi in &w.parts {
                    let Some(p) = v.body.parts.get(pi as usize) else {
                        continue;
                    };
                    if p.lod.is_some_and(|l| l != 0) {
                        continue;
                    }
                    let Some(m) = v.body.meshes.get(p.mesh as usize) else {
                        continue;
                    };
                    each(&m.positions, |q| {
                        let q = placed(p, q);
                        r = r.max((q[1] - w.centre[1]).abs());
                    });
                }
                (r, true)
            }
        };
        wheels[w.place as usize] = Some((w.centre, r, from_mesh));
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (pi, p) in v.body.parts.iter().enumerate() {
        if p.lod.is_some_and(|l| l != 0) || wheel_parts.contains(&(pi as u32)) {
            continue;
        }
        let Some(m) = v.body.meshes.get(p.mesh as usize) else {
            continue;
        };
        each(&m.positions, |q| {
            let q = placed(p, q);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        });
    }
    Rec {
        wheels,
        body_low: lo[1],
        body_lo: lo,
        body_hi: hi,
        lift: v.placement.as_ref().and_then(|p| p.lift_m),
    }
}

type Built = (RaceBuild, f64, f64, Option<vehicle::seat::Seat>);

fn build(data: &ClassicData, presenter: &vehicle::Presenter, car: &Car) -> Result<Built, String> {
    if let Some(code) = car.id.strip_prefix("gt2-") {
        let (code, tune) = gt2_stock(data, code)?;
        let rb = data
            .free_drive_tuned(code, code, &tune, "seattle", RaceOptions::default(), 0)
            .map_err(|e| e.0)?;
        return Ok((rb, f64::NAN, f64::NAN, None));
    }
    let p = presenter.present(car)?;
    let ride = p.spec.spec.body.ride_height_m;
    let rb = data
        .free_drive_presented(&p, "seattle", RaceOptions::default(), 0)
        .map_err(|e| e.0)?;
    // the seat the race draw uses (game race.rs)
    let wheels: Vec<vehicle::seat::RecordWheel> = car
        .visual
        .wheels
        .iter()
        .map(|w| vehicle::seat::RecordWheel {
            place: w.place,
            centre: w.centre,
        })
        .collect();
    let seat = vehicle::seat::seat(car.id.split('-').next().unwrap_or(""), &wheels, &p.axles);
    Ok((rb, ride[0].unwrap_or(f64::NAN), ride[1].unwrap_or(f64::NAN), seat))
}

#[test]
#[ignore = "CARLOOK discovery: needs the installed OVols"]
fn carlook_tire_gap() {
    if std::env::var_os("CARLOOK").is_none() {
        return;
    }
    let root = var("GTL_OVOL_ROOT", ".cache/gt-legacy/ovol");
    let out = var("CARLOOK_OUT", ".cache/gt-legacy/carlook/fit.tsv");
    let only: Option<String> = std::env::var("CARLOOK_CAR").ok();
    let opened: Vec<Ovol> = TITLES
        .iter()
        .map(|t| Ovol::open(&root.join(t)).expect("an OVol"))
        .collect();
    let data = ClassicData::read(&opened[1]).expect("GT2's classic data");
    let presenter = vehicle::Presenter::new(&opened[1]).expect("the presenter");
    let course = load::read_course(&opened[1], "seattle").expect("seattle");
    let mut rows = vec![
        "id\tstatus\tseat_dy\tseat_dz\tseated_gap_f\tseated_gap_r\tseated_gap_mean\tdrawn_tire_gap\tride_f\tride_r\tphys_cy_f\tphys_r_f\trec_cy_f\trec_r_f\tgap_f\tgap_r\tgap_mean\tbody_low_over_road\trec_x_f\tphys_x_f\trec_z_f\tphys_z_f\trec_z_r\tphys_z_r\tbox_lo_z\tbox_hi_z\tradius_from_mesh\tlift"
            .to_string(),
    ];
    for (t, title) in TITLES.iter().enumerate() {
        let o = &opened[t];
        let list = ids(o, Kind::Car);
        eprintln!("carlook: {title}: {} cars", list.len());
        for id in list {
            if only.as_deref().is_some_and(|c| c != id) {
                continue;
            }
            let key = Key {
                id: id.clone(),
                kind: Kind::Car.tag(),
                sub: 0,
            };
            let car: Car = match o.read_record(&key) {
                Some(Ok(c)) => c,
                _ => continue,
            };
            let rec = rec_facts(&car);
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&data, &presenter, &car)));
            let (rb, rf, rr, seat) = match got {
                Ok(Ok(x)) => x,
                Ok(Err(e)) => {
                    rows.push(format!("{id}\trefused: {}", e.replace('\t', " ")));
                    continue;
                }
                Err(_) => {
                    rows.push(format!("{id}\tpanic"));
                    continue;
                }
            };
            let Ok(mut w) = load::build_world(&data.tables, &course, &rb) else {
                rows.push(format!("{id}\tno world"));
                continue;
            };
            let mut r = Runner::new();
            let mut n = 0;
            for _ in 0..3000 {
                let st = r.frame(&mut w, FrameRecord::default());
                if st.outcome.ticked && !w.race.hold.holding() {
                    n += 1;
                    if n == 90 {
                        break;
                    }
                }
            }
            let c = &w.cars;
            let wc = &c.render.rows[0].wheel_contacts.0;
            let dt = &c.spec.rows[0].drivetrain;
            let place = |k: usize, a: usize| f64::from(wc[k][a]) / 4096.0;
            let rad = |a: usize| dt.wheel_radius.0[a].to_si();
            let mut gaps = [f64::NAN; 4];
            for (k, gap) in gaps.iter_mut().enumerate() {
                if let Some((cen, rr_, _)) = rec.wheels[k] {
                    let phys_bottom = place(k, 1) - rad(k / 2);
                    let rec_bottom = f64::from(cen[1]) - f64::from(rr_);
                    *gap = rec_bottom - phys_bottom;
                }
            }
            let road: f64 = (0..4).map(|k| place(k, 1) - rad(k / 2)).sum::<f64>() / 4.0;
            let mean = gaps.iter().filter(|g| g.is_finite()).sum::<f64>()
                / gaps.iter().filter(|g| g.is_finite()).count().max(1) as f64;
            // as drawn: the record's wheel centers moved with the seated body (the arches), and the drawn tire
            // (an imported car's own wheel parts at the physics wheel center, scaled to the race tire; GT2's: the same)
            let (dy, dz) = seat.map_or((0.0, 0.0), |s| (s.body[1], s.body[2]));
            let mut seated = [f64::NAN; 4];
            for (k, gap) in seated.iter_mut().enumerate() {
                if let Some((cen, rr_, _)) = rec.wheels[k] {
                    *gap = f64::from(cen[1]) + dy - f64::from(rr_) - (place(k, 1) - rad(k / 2));
                }
            }
            let fin: Vec<f64> = seated.iter().copied().filter(|g| g.is_finite()).collect();
            let seated_mean = fin.iter().sum::<f64>() / fin.len().max(1) as f64;
            let drawn = (0..4)
                .filter_map(|k| {
                    let (_, rr_, _) = rec.wheels[k]?;
                    let q = rad(k / 2) / f64::from(rr_);
                    let r = if q.is_finite() && (0.7..=1.4).contains(&q) {
                        rad(k / 2)
                    } else {
                        f64::from(rr_)
                    };
                    Some(r - rad(k / 2))
                })
                .fold(0.0f64, |a, g| if g.abs() > a.abs() { g } else { a });
            let f = rec.wheels[0];
            let rear = rec.wheels[2];
            rows.push(format!(
                "{id}\tok\t{dy:.3}\t{dz:.3}\t{:.3}\t{:.3}\t{seated_mean:.3}\t{drawn:.3}\t{rf:.3}\t{rr:.3}\t{:.3}\t{:.3}\t{}\t{}\t{:.3}\t{:.3}\t{mean:.3}\t{:.3}\t{}\t{:.3}\t{}\t{:.3}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}",
                (seated[0] + seated[1]) / 2.0,
                (seated[2] + seated[3]) / 2.0,
                place(0, 1),
                rad(0),
                f.map_or("-".into(), |w| format!("{:.3}", w.0[1])),
                f.map_or("-".into(), |w| format!("{:.3}", w.1)),
                (gaps[0] + gaps[1]) / 2.0,
                (gaps[2] + gaps[3]) / 2.0,
                f64::from(rec.body_low) - road,
                f.map_or("-".into(), |w| format!("{:.3}", w.0[0])),
                place(0, 0),
                f.map_or("-".into(), |w| format!("{:.3}", w.0[2])),
                place(0, 2),
                rear.map_or("-".into(), |w| format!("{:.3}", w.0[2])),
                place(2, 2),
                rec.body_lo[2],
                rec.body_hi[2],
                f.is_some_and(|w| w.2),
                rec.lift.map_or("-".into(), |l| format!("{l:.3}")),
            ));
            let _ = rec.body_hi[0];
        }
    }
    if let Some(d) = out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&out, rows.join("\n") + "\n").expect("the TSV");
    eprintln!("carlook: {} rows to {}", rows.len() - 1, out.display());
}
