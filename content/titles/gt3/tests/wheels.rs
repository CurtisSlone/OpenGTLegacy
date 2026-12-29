//! Wheel placement of an installed `gt3` volume against the earlier port's rules (run with `--ignored`; reads only):
//! `GT3_DISC` (the disc, for paramdb), `GT3_INSTALLED` (the OVol root `ovol-install` wrote), `GT3_WHEEL_REPORT` (a file
//! for the per-car table). The rules: z = -+ the wheelbase / 2, x = +- (the tread
//! less 2 x the inset) / 2 at the tire's middle (racing modify +50 / +52, +61 / +62; the wheel model's face at the
//! tire's outer side), the tread radius R from the tire size, the wheel model scaled b = R - 0.75 sw, the wheel center
//! at y = R - q over the body's model origin (q the ride height, suspension +84; the body's `lod0` instance is lifted
//! by q so the ground is y = 0). The record keeps every wheel in the right
//! wheel's frame (6.1: the draw turns the left ones), so the left tires' middles are the right's, x negated, plus
//! the 4 mm sidewall offset turned the other way. A report: it fails only when a car record does not read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, Visual};
use ovol::models::records::mesh::Positions;
use title_gt3::vol::{Gt3Disc, Inflated};
use title_gt3::{data, parts};

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

/// Every vertex of the body instances `parts` (or of every level 0 instance not a wheel's, when `parts` is None), in
/// the car frame, with its instance and mesh names.
fn points(v: &Visual, parts: Option<&[u32]>) -> Vec<(String, [f64; 3])> {
    let wheel_parts: Vec<u32> = v.wheels.iter().flat_map(|w| w.parts.iter().copied()).collect();
    let mut out = Vec::new();
    for (k, inst) in v.body.parts.iter().enumerate() {
        let k = u32::try_from(k).unwrap_or(u32::MAX);
        let take = match parts {
            Some(ps) => ps.contains(&k),
            None => inst.lod.is_none_or(|l| l == 0) && !wheel_parts.contains(&k),
        };
        let Some(m) = v.body.meshes.get(inst.mesh as usize).filter(|_| take) else {
            continue;
        };
        let l = &inst.linear;
        let w = |p: [f64; 3]| {
            [0, 1, 2].map(|a| {
                inst.origin[a] + f64::from(l[0][a]) * p[0] + f64::from(l[1][a]) * p[1] + f64::from(l[2][a]) * p[2]
            })
        };
        let name = format!("{} {}", inst.name, m.name);
        match &m.positions {
            Positions::F32(ps) => out.extend(ps.iter().map(|p| (name.clone(), w(p.map(f64::from))))),
            Positions::Q16 { offset, scale, data } => out.extend(data.iter().map(|q| {
                (
                    name.clone(),
                    w([0, 1, 2].map(|a| f64::from(offset[a]) + f64::from(scale[a]) * f64::from(q[a]))),
                )
            })),
        }
    }
    out
}

fn bounds<'a>(ps: impl Iterator<Item = &'a [f64; 3]>) -> Option<([f64; 3], [f64; 3])> {
    let (mut lo, mut hi, mut any) = ([f64::MAX; 3], [f64::MIN; 3], false);
    for p in ps {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
        any = true;
    }
    any.then_some((lo, hi))
}

#[test]
#[ignore = "needs a GT3 disc image and an installed GT3 volume"]
fn wheels_follow_the_legacy_rules() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let dbs = data::paramdbs(&Inflated(&gt3)).expect("paramdbs");
    let root = std::env::var_os("GT3_INSTALLED")
        .map(PathBuf::from)
        .expect("GT3_INSTALLED");
    let v = Volume::open(&root.join("gt3")).expect("installed volume");
    let mut cars: BTreeMap<String, Car> = BTreeMap::new();
    for model in parts::cars(&gt3) {
        let id = data::car_id(&model);
        let k = Key {
            id: id.clone(),
            kind: Kind::Car.tag(),
            sub: 0,
        };
        let Some(u) = v.unpacked(&k) else { continue };
        let u = u.unwrap_or_else(|e| panic!("{id}: {e}"));
        cars.insert(
            model,
            decode_blocks::<Car>(&u, &id).unwrap_or_else(|e| panic!("{id}: {}", e.0)),
        );
    }
    // the body boxes (level 0, wheels left out) for the cars with no rows: a linked car with the same box size
    let size = |c: &Car| {
        bounds(points(&c.visual, None).iter().map(|(_, p)| p)).map(|(lo, hi)| [0, 1, 2].map(|a| hi[a] - lo[a]))
    };
    let mut report = String::from(
        "model\twheels\tdz front\tdz rear\tdx front\tdx rear\tdy front\tdy rear\tdr front\tdr rear\tdb front\tdb rear\tq\tlift\tunit rim front\tunit rim rear\n",
    );
    let (mut checked, mut no_rows) = (0, Vec::new());
    let mut off: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut worst: BTreeMap<&str, (f64, String)> = BTreeMap::new();
    for (model, car) in &cars {
        let (Some((fa, ra)), Some(q)) = (data::axles(&dbs, model), data::ride_height(&dbs, model)) else {
            // the nearest linked body by box size, for the report
            let own = size(car);
            let near = cars
                .iter()
                .filter(|(m, _)| data::axles(&dbs, m).is_some())
                .filter_map(|(m, c)| {
                    let (a, b) = (own?, size(c)?);
                    Some((m.clone(), (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f64, f64::max)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            no_rows.push(format!(
                "{model} ({} wheels; box {own:.3?}; nearest linked box {near:.4?})",
                car.visual.wheels.len()
            ));
            continue;
        };
        checked += 1;
        // the body's lift: its level 0 instance's origin
        let lift = car
            .visual
            .body
            .parts
            .iter()
            .find(|i| i.name == "lod0")
            .map_or(0.0, |i| i.origin[1]);
        let mut row = format!("{model}\t{}", car.visual.wheels.len());
        let mut d: BTreeMap<&str, [f64; 2]> = BTreeMap::new();
        let mut unit = [f64::NAN; 2];
        for (k, a) in [(0usize, fa), (1, ra)] {
            let Some(w) = car.visual.wheels.iter().find(|w| usize::from(w.place) == 2 * k + 1) else {
                continue;
            };
            let pts = points(&car.visual, Some(&w.parts));
            let tire = bounds(pts.iter().filter(|(n, _)| n.contains("tire")).map(|(_, p)| p));
            let rim = bounds(pts.iter().filter(|(n, _)| n.contains("rim")).map(|(_, p)| p));
            let r = f64::from(a.radius);
            let b = r - 0.75 * (r - f64::from(a.rim_radius));
            d.entry("dz").or_default()[k] = f64::from(w.centre[2]).abs() - f64::from(a.z.abs());
            // the tire's middle: the tread's inner face (-W/2) and the sidewall ring's (W/2 + 4 mm)
            d.entry("dx").or_default()[k] = tire.map_or(f64::NAN, |(lo, hi)| {
                ((lo[0] + hi[0]) / 2.0 - 0.002).abs() - f64::from(a.x - a.inset)
            });
            d.entry("dy").or_default()[k] = (f64::from(w.centre[1]) - lift) - (r - f64::from(q));
            d.entry("dr").or_default()[k] = tire.map_or(f64::NAN, |(lo, hi)| (hi[1] - lo[1]) / 2.0 - r);
            // the rim's y half height against b (the unit wheel's y within +-1)
            d.entry("db").or_default()[k] = rim.map_or(f64::NAN, |(lo, hi)| (hi[1] - lo[1]) / 2.0 - b);
            // the wheel model's own half height in its unit frame (the rim's half height / b): the same on both
            // axles when the scale is b (one wheel model per car), past 1 where the model's lip reaches beyond it
            unit[k] = rim.map_or(f64::NAN, |(lo, hi)| (hi[1] - lo[1]) / 2.0 / b);
        }
        for key in ["dz", "dx", "dy", "dr", "db"] {
            let [f, r] = d.get(key).copied().unwrap_or([f64::NAN; 2]);
            row += &format!("\t{f:+.4}\t{r:+.4}");
            let big = f.abs().max(r.abs());
            if big > 0.01 || big.is_nan() {
                off.entry(key).or_default().push(model.clone());
            }
            let w = worst.entry(key).or_insert((0.0, String::new()));
            if big > w.0 {
                *w = (big, model.clone());
            }
        }
        report += &format!("{row}\t{q:.3}\t{lift:.3}\t{:.4}\t{:.4}\n", unit[0], unit[1]);
    }
    let mut summary = format!(
        "GT3 wheels: {} cars, {checked} checked, {} with no rows: {no_rows:?}\n",
        cars.len(),
        no_rows.len()
    );
    for (k, cs) in &off {
        let first: Vec<&String> = cs.iter().take(12).collect();
        summary += &format!("  off by more than 1 cm, {k}: {} cars (first {first:?})\n", cs.len());
    }
    for (k, (w, c)) in &worst {
        summary += &format!("  worst {k}: {w:.4} m ({c})\n");
    }
    if let Some(p) = std::env::var_os("GT3_WHEEL_REPORT") {
        std::fs::write(p, format!("{summary}\n{report}")).expect("report");
    }
    println!("{summary}");
}
