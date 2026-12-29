//! Wheel placement of an installed `gt4` volume against the earlier port's rules (run with `--ignored`; reads only):
//! `GT4_DISC` (the disc, for SpecDB), `GT4_INSTALLED` (the OVol root `ovol-install` wrote), `GT4_WHEEL_REPORT` (a file
//! for the per-car table). The rules: z = -+ the wheelbase / 2
//! (CHASSIS), the tire's middle at x = +- (the tread - 2 x the inset) / 2 (RACINGMODIFY +2 / +4, +19 / +20; GT4's
//! wheel origin is the tire's outer face, moved out by the tire's own middle), the tread radius from TIRESIZE, the wheel center at y = R - q over the body's
//! model origin (q the stock ride height, SUSPENSION +4 / +10), one right wheel model mirrored for the left side. A
//! car with no SpecDB row is checked against the car the insertion file links it to (`data_from`). A report:
//! it fails only when a car record does not read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, Visual};
use ovol::models::records::mesh::Positions;
use title_gt4::data;
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

/// Every vertex of the body instances `parts` (car frame), with its mesh's name.
fn points(v: &Visual, parts: &[u32]) -> Vec<(String, [f64; 3])> {
    let mut out = Vec::new();
    for &k in parts {
        let Some(inst) = v.body.parts.get(k as usize) else {
            continue;
        };
        let Some(m) = v.body.meshes.get(inst.mesh as usize) else {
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

/// What one wheel measures: (center x, y, z) from the record, the tire's x middle, its tread radius.
struct Measured {
    centre: [f64; 3],
    tire_mid_x: Option<f64>,
    tire_r: Option<f64>,
}

fn measure(v: &Visual) -> Vec<(u8, Measured)> {
    v.wheels
        .iter()
        .map(|w| {
            let pts = points(v, &w.parts);
            let tire: Vec<[f64; 3]> = pts
                .iter()
                .filter(|(n, _)| n.contains("tire"))
                .map(|(_, p)| *p)
                .collect();
            let (lo, hi) = tire.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(mut lo, mut hi), p| {
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
                (lo, hi)
            });
            let any = !tire.is_empty();
            (
                w.place,
                Measured {
                    centre: w.centre.map(f64::from),
                    tire_mid_x: any.then(|| (lo[0] + hi[0]) / 2.0),
                    tire_r: any.then(|| (hi[1] - lo[1]) / 2.0),
                },
            )
        })
        .collect()
}

#[test]
#[ignore = "needs a GT4 disc image and an installed GT4 volume"]
fn wheels_follow_the_legacy_rules() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let sdb = data::Specdb::open(&gt4).expect("SpecDB");
    let root = std::env::var_os("GT4_INSTALLED")
        .map(PathBuf::from)
        .expect("GT4_INSTALLED");
    let v = Volume::open(&root.join("gt4")).expect("installed volume");
    let mut cars: BTreeMap<String, Car> = BTreeMap::new();
    for code in data::car_codes(&gt4) {
        let id = data::car_id(&code);
        let k = Key {
            id: id.clone(),
            kind: Kind::Car.tag(),
            sub: 0,
        };
        let Some(u) = v.unpacked(&k) else { continue };
        let u = u.unwrap_or_else(|e| panic!("{id}: {e}"));
        cars.insert(
            code,
            decode_blocks::<Car>(&u, &id).unwrap_or_else(|e| panic!("{id}: {}", e.0)),
        );
    }
    // GT4_WHEEL_DEBUG=code,code: each body instance's name, level and box (car frame)
    for code in std::env::var("GT4_WHEEL_DEBUG")
        .unwrap_or_default()
        .split(',')
        .filter(|c| !c.is_empty())
    {
        let Some(car) = cars.get(code) else { continue };
        println!("{code}: lod0_box {:?}", data::lod0_box(&car.visual));
        for (k, inst) in car.visual.body.parts.iter().enumerate() {
            let p = points(&car.visual, &[u32::try_from(k).unwrap_or(u32::MAX)]);
            let lo = [0, 1, 2].map(|a| p.iter().map(|x| x.1[a]).fold(f64::MAX, f64::min));
            let hi = [0, 1, 2].map(|a| p.iter().map(|x| x.1[a]).fold(f64::MIN, f64::max));
            println!(
                "  {k} {} lod {:?} lo {lo:.3?} hi {hi:.3?}",
                p.first().map_or("", |x| x.0.as_str()),
                inst.lod
            );
        }
    }
    // a car file with no SpecDB row: the car GT4's insert facts link it to (`data_from`)
    let decided = assets::repository_decided().expect("the game volume");
    let ins = title_gt4::install::inserts(&decided).expect("GT4's facts");
    let code_of: BTreeMap<String, &String> = cars.keys().map(|c| (data::car_id(c), c)).collect();
    let mut report = String::from(
        "code\trows of\twheels\tdz front\tdz rear\tdx front\tdx rear\tdy front\tdy rear\tdr front\tdr rear\tmirror\tq front\tq rear\n",
    );
    // (cars checked, no rows, no wheels, off by more than 1 cm per measure)
    let (mut checked, mut no_rows, mut no_wheels) = (0, Vec::new(), Vec::new());
    let mut off: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut worst: BTreeMap<&str, (f64, String)> = BTreeMap::new();
    for (code, car) in &cars {
        let from = if sdb.row_of(code).is_some() {
            Some(code.as_str())
        } else {
            ins.get(&data::car_id(code), ovol::insert::Field::DataFrom)
                .and_then(|e| code_of.get(&e.value))
                .map(|c| c.as_str())
        };
        let Some(from) = from else {
            no_rows.push(code.clone());
            continue;
        };
        let (Some((fa, ra)), Some(q)) = (sdb.draw_rows(from).axles, sdb.ride_heights(from)) else {
            no_rows.push(code.clone());
            continue;
        };
        let m = measure(&car.visual);
        if m.len() != 4 {
            no_wheels.push(format!("{code} ({} wheels)", m.len()));
            continue;
        }
        checked += 1;
        let lift = car.visual.placement.as_ref().and_then(|p| p.lift_m).unwrap_or(0.0);
        let mut row = format!("{code}\t{from}\t4");
        let mut d: BTreeMap<&str, [f64; 2]> = BTreeMap::new();
        for (k, a) in [(0usize, fa), (1, ra)] {
            // the right wheel of the axle (places 1 and 3) and its left twin
            let (_, r) = &m[2 * k + 1];
            let r_rule = f64::from(a.radius);
            d.entry("dz").or_default()[k] = r.centre[2].abs() - f64::from(a.z.abs());
            d.entry("dx").or_default()[k] = r.tire_mid_x.map_or(f64::NAN, f64::abs) - f64::from(a.x - a.inset);
            d.entry("dy").or_default()[k] = (r.centre[1] - lift) - (r_rule - f64::from(q[k]));
            d.entry("dr").or_default()[k] = r.tire_r.map_or(f64::NAN, |t| t - r_rule);
        }
        // mirror: the left wheel's tire middle is the right's, x negated (within 1 mm)
        let mirrored = (0..2).all(|k| match (m[2 * k].1.tire_mid_x, m[2 * k + 1].1.tire_mid_x) {
            (Some(l), Some(r)) => (l + r).abs() < 0.001,
            _ => false,
        });
        for key in ["dz", "dx", "dy", "dr"] {
            let [f, r] = d[key];
            row += &format!("\t{f:+.4}\t{r:+.4}");
            let big = f.abs().max(r.abs());
            if big > 0.01 || big.is_nan() {
                off.entry(key).or_default().push(code.clone());
            }
            let w = worst.entry(key).or_insert((0.0, String::new()));
            if big > w.0 {
                *w = (big, code.clone());
            }
        }
        if !mirrored {
            off.entry("mirror").or_default().push(code.clone());
        }
        report += &format!("{row}\t{mirrored}\t{:.3}\t{:.3}\n", q[0], q[1]);
    }
    let mut summary = format!(
        "GT4 wheels: {} cars, {checked} checked, {} with no rows (own or linked): {:?}, {} without 4 wheels: {:?}\n",
        cars.len(),
        no_rows.len(),
        no_rows,
        no_wheels.len(),
        no_wheels
    );
    for (k, cs) in &off {
        let first: Vec<&String> = cs.iter().take(12).collect();
        summary += &format!("  off by more than 1 cm, {k}: {} cars (first {first:?})\n", cs.len());
    }
    for (k, (w, c)) in &worst {
        summary += &format!("  worst {k}: {w:.4} m ({c})\n");
    }
    if let Some(p) = std::env::var_os("GT4_WHEEL_REPORT") {
        std::fs::write(p, format!("{summary}\n{report}")).expect("report");
    }
    println!("{summary}");
}
