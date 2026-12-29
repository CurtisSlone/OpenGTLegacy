//! GT2 wheels of an installed `gt2` volume against GT2's garage (run with `--ignored`; reads only): `GT2_DISC` (the
//! disc, for the `.cdo` wheel tables and the `.cdp` paints), `GT2_INSTALLED` (the OVol root `ovol-install` wrote),
//! `GT2_WHEEL_REPORT` (a file for the per-car table), `GT2_WHEEL_RULE` (`garage`, the default, or `legacy`: the
//! rule the install was made under, for a before census).
//!
//! The garage's rules (resident `800613A0`, `80061414`,
//! `80066E08`): each wheel's tire middle at the `.cdo`'s menu x (the stored x is the tire's outer face), y and z as
//! stored; the tire the `.cdo`'s menu radius and width; every tread face seen from outside the tire black (its
//! back side), the tread color only inside. Measured from the installed LOD 0 tread meshes: the vertices' box
//! (middle x, center y and z, half height = the radius, width) and, per paint, the texel each face shows from
//! outside the tire (a two-sided material: its texel; a culled one: its texel when its front is the outside).
//!
//! With the garage rule the test fails when a car is off by more than 1 cm or shows a tire face from outside that is
//! not black; with the earlier port's rule it only reports.

use std::collections::BTreeMap;
use std::path::PathBuf;

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::container::volume::VolumeName;
use ovol::models::records::car::{Car, MeshSet};
use ovol::models::records::mesh::{Colors, Indices, Positions};
use ovol::models::records::texture::{Pixels, TexSet};
use title_gt2::draw::{cdo, cdp};
use title_gt2::vol::Gt2Disc;

/// One wheel's LOD 0 tire as installed: the box of its tread vertices (wheel frame placed in the car frame) and the
/// texels its faces show from outside, per paint.
#[derive(Default)]
struct Tire {
    lo: [f64; 3],
    hi: [f64; 3],
    outside: BTreeMap<[u8; 4], usize>,
}

/// A texel of texture `tr` (+ band) at `uv`, as the stock wheel test reads it.
fn texel(tex: &TexSet, tr: (u32, u16), band: u16, uv: [f32; 2]) -> Option<[u8; 4]> {
    let tx = tex.textures.get(tr.0 as usize)?;
    let Pixels::Palette {
        bits,
        indices,
        palettes,
    } = &tx.pixels
    else {
        return None;
    };
    let stride = (tx.width as usize * usize::from(*bits)).div_ceil(8);
    let x = ((uv[0] * tx.width as f32) as usize).min(tx.width as usize - 1);
    let y = ((uv[1] * tx.height as f32) as usize).min(tx.height as usize - 1);
    let b = *indices.get(y * stride + if *bits == 8 { x } else { x / 2 })?;
    let i = if *bits == 8 { b } else { b >> ((x & 1) * 4) & 15 };
    palettes
        .get(usize::from(tr.1) + usize::from(band))?
        .get(usize::from(i))
        .copied()
}

/// The LOD 0 tire of the wheel placed at `centre` in `set`. The instances are found by their origin: a GT2 wheel's
/// `parts` list one instance only (`lod1 tread`, the earlier port's adapter numbering kept, `draw/view.rs`), and the
/// night set has its own instances.
fn tire(set: &MeshSet, tex: &TexSet, centre: [f32; 3]) -> Option<Tire> {
    let mut t = Tire {
        lo: [f64::MAX; 3],
        hi: [f64::MIN; 3],
        ..Tire::default()
    };
    let mut any = false;
    for inst in &set.parts {
        let at = (0..3).all(|a| (inst.origin[a] - f64::from(centre[a])).abs() < 1e-4);
        if !(inst.name == "lod0 tread" || inst.name == "lod0 tread outside") || !at {
            continue;
        }
        let m = set.meshes.get(inst.mesh as usize)?;
        let pos: Vec<[f64; 3]> = match &m.positions {
            Positions::F32(ps) => ps.iter().map(|p| p.map(f64::from)).collect(),
            Positions::Q16 { offset, scale, data } => data
                .iter()
                .map(|q| [0, 1, 2].map(|a| f64::from(offset[a]) + f64::from(scale[a]) * f64::from(q[a])))
                .collect(),
        };
        let l = &inst.linear;
        let w = |p: [f64; 3]| {
            [0, 1, 2].map(|a| {
                inst.origin[a] + f64::from(l[0][a]) * p[0] + f64::from(l[1][a]) * p[1] + f64::from(l[2][a]) * p[2]
            })
        };
        for p in &pos {
            let q = w(*p);
            t.lo = [0, 1, 2].map(|a| t.lo[a].min(q[a]));
            t.hi = [0, 1, 2].map(|a| t.hi[a].max(q[a]));
            any = true;
        }
        let idx: Vec<u32> = match &m.indices {
            Indices::U16(x) => x.iter().map(|&i| u32::from(i)).collect(),
            Indices::U32(x) => x.clone(),
        };
        let no_uvs = Vec::new();
        let uvs = m.uvs.as_ref().unwrap_or(&no_uvs);
        for dr in &m.ranges {
            let mat = set.materials.get(dr.material as usize)?;
            let refs: Vec<(u32, u16)> = if mat.variants.is_empty() {
                mat.texture.iter().map(|r| (r.texture, r.palette)).collect()
            } else {
                mat.variants.iter().map(|r| (r.texture, r.palette)).collect()
            };
            // which winding the outside sees: two-sided both, culled the front (in the mesh's own frame: the
            // renderer flips the culled side of a mirroring instance, so the mesh frame decides)
            let sort = mat.ps1_sort.as_ref();
            let two = mat.double_sided || sort.is_some_and(|s| !s.cull);
            let front_ccw = sort.is_none_or(|s| s.front_ccw);
            for tri in idx[dr.first as usize..(dr.first + dr.count) as usize].chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|j| pos[tri[j] as usize]);
                let (e1, e2) = ([0, 1, 2].map(|j| b[j] - a[j]), [0, 1, 2].map(|j| c[j] - a[j]));
                let n = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let mid = [0, 1, 2].map(|j| (a[j] + b[j] + c[j]) / 3.0);
                // counter-clockwise seen from outside the tire (the wheel's center is the mesh origin)
                let ccw_out = n[0] * mid[0] + n[1] * mid[1] + n[2] * mid[2] > 0.0;
                if !(two || ccw_out == front_ccw) {
                    continue;
                }
                for &r in &refs {
                    if let Some(px) = texel(tex, r, dr.band, uvs[tri[0] as usize]) {
                        *t.outside.entry(px).or_default() += 1;
                    }
                }
                // untextured: the vertex color
                if refs.is_empty() {
                    let i = tri[0] as usize;
                    let px = match &m.colors {
                        Some(Colors::U8(c)) => c.get(i).copied(),
                        Some(Colors::F32(c)) => c.get(i).map(|c| c.map(|x| (x * 255.0).round() as u8)),
                        None => Some([255; 4]),
                    };
                    if let Some(px) = px {
                        *t.outside.entry(px).or_default() += 1;
                    }
                }
            }
        }
    }
    any.then_some(t)
}

#[test]
#[ignore = "needs an installed GT2 OVol and the GT2 disc image"]
fn wheels_follow_the_garage() {
    let disc = std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image");
    let img = Image::open(&disc).expect("disc image");
    let gt2d = Gt2Disc::open(&img).expect("GT2.VOL");
    let root = std::env::var_os("GT2_INSTALLED")
        .map(PathBuf::from)
        .expect("GT2_INSTALLED");
    let legacy = std::env::var("GT2_WHEEL_RULE").is_ok_and(|r| r == "legacy");
    let o = Ovol::open(&root).expect("OVol");
    let v: &Volume = o
        .volumes
        .iter()
        .find(|(n, _)| *n == VolumeName::Gt2)
        .map(|(_, v)| v)
        .expect("a gt2 volume");
    let mut report = String::from(
        "id\tset\tdx front\tdx rear\tdy front\tdy rear\tdz front\tdz rear\tdr front\tdr rear\tdw front\tdw rear\toutside\ttread color\n",
    );
    let (mut cars, mut sets) = (0usize, 0usize);
    let mut off: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut worst: BTreeMap<&str, (f64, String)> = BTreeMap::new();
    let mut colors: BTreeMap<&str, usize> = BTreeMap::new();
    let mut bad: Vec<String> = Vec::new();
    for i in 0..v.index.len() {
        let r = v.index.row(i);
        if r.kind != Kind::Car.tag() {
            continue;
        }
        let key = v.index.entry(&r).key;
        let id = key.id.clone();
        let car: Car = match o.read_record(&key) {
            Some(Ok(c)) => c,
            other => {
                bad.push(format!("{id}: car {:?}", other.map(|x| x.err())));
                continue;
            }
        };
        let tk = Key {
            id: id.clone(),
            kind: Kind::TexSet.tag(),
            sub: 0,
        };
        let Some(Ok(tex)) = o.read_record::<TexSet>(&tk) else {
            bad.push(format!("{id}: no texture set"));
            continue;
        };
        let code = id.trim_start_matches("gt2-");
        cars += 1;
        let mut car_off: Vec<&str> = Vec::new();
        for (set, ext, pext) in [
            (Some(&car.visual.body), "cdo", "cdp"),
            (car.visual.night.as_ref(), "cno", "cnp"),
        ] {
            let Some(set) = set else { continue };
            let Some(m) = gt2d
                .file(&format!("carobj/{code}.{ext}.gz"))
                .and_then(|g| title_gt2::rows::gunzip(&g).ok())
                .and_then(|d| cdo::parse(&d).ok())
            else {
                bad.push(format!("{id}: no {ext}"));
                continue;
            };
            let paints = gt2d
                .file(&format!("carobj/{code}.{pext}.gz"))
                .and_then(|g| title_gt2::rows::gunzip(&g).ok())
                .and_then(|d| cdp::parse(&d).ok());
            sets += 1;
            let unit = |x: i16| f64::from(x) / 4096.0;
            let mut d: BTreeMap<&str, [f64; 2]> = BTreeMap::new();
            let mut outside: BTreeMap<[u8; 4], usize> = BTreeMap::new();
            let mut ok = true;
            for w in &car.visual.wheels {
                let p = usize::from(w.place);
                let Some(t) = tire(set, &tex, w.centre) else {
                    bad.push(format!("{id} {ext}: wheel {p} has no LOD 0 tread"));
                    ok = false;
                    continue;
                };
                for (c, n) in &t.outside {
                    *outside.entry(*c).or_default() += n;
                }
                // the right wheel of each axle (places 1 and 3) gives the table's numbers; every wheel is checked
                let (axle, s) = (p / 2, m.wheels.get(p).copied().unwrap_or_default());
                let mid = [0, 1, 2].map(|a| (t.lo[a] + t.hi[a]) / 2.0);
                let dy = mid[1] - unit(s[1]);
                let dz = mid[2] - unit(s[2]);
                let dr = (t.hi[1] - t.lo[1]) / 2.0 - f64::from(m.menu_wheels[2 * axle]) / 4096.0;
                let dw = (t.hi[0] - t.lo[0]) - f64::from(m.menu_wheels[2 * axle + 1]) / 4096.0;
                // x against the garage's menu x under either rule (a before census measures the earlier port's
                // distance)
                let dx = mid[0].abs() - unit(s[3]).abs();
                for (k, val) in [("dx", dx), ("dy", dy), ("dz", dz), ("dr", dr), ("dw", dw)] {
                    let e = d.entry(k).or_default();
                    if val.abs() > e[axle].abs() {
                        e[axle] = val;
                    }
                }
            }
            if !ok || car.visual.wheels.len() != 4 {
                bad.push(format!("{id} {ext}: {} wheels", car.visual.wheels.len()));
                continue;
            }
            let mut row = format!("{id}\t{ext}");
            for k in ["dx", "dy", "dz", "dr", "dw"] {
                let [f, r] = d.get(k).copied().unwrap_or([f64::NAN; 2]);
                row += &format!("\t{f:+.4}\t{r:+.4}");
                let big = f.abs().max(r.abs());
                if big > 0.01 || big.is_nan() {
                    car_off.push(k);
                }
                let w = worst.entry(k).or_insert((0.0, String::new()));
                if big > w.0 {
                    *w = (big, format!("{id} {ext}"));
                }
            }
            // the color seen from outside: black, or the tread color (sub-palette 0's color 0) of a light or dark
            // tire (any channel at 0x60 or more: light)
            let black = outside.keys().all(|c| c[..3] == [0, 0, 0]);
            let class = if outside.is_empty() {
                "none"
            } else if black {
                "black"
            } else if outside.keys().any(|c| c[..3].iter().any(|&x| x >= 0x60)) {
                "light"
            } else {
                "dark"
            };
            *colors.entry(class).or_default() += 1;
            if class != "black" {
                car_off.push("color");
            }
            let tread = paints
                .as_ref()
                .and_then(|t| t.paints.first())
                .map(|p| format!("{:04X}", p.colors[0][0]))
                .unwrap_or_default();
            report += &format!("{row}\t{class}\t{tread}\n");
        }
        car_off.sort_unstable();
        car_off.dedup();
        for k in car_off {
            off.entry(k).or_default().push(id.clone());
        }
    }
    let mut summary = format!(
        "GT2 wheels ({} rule): {cars} cars, {sets} model sets; seen from outside per set {colors:?}; {} not read: {:?}\n",
        if legacy { "legacy" } else { "garage" },
        bad.len(),
        bad.iter().take(10).collect::<Vec<_>>()
    );
    for (k, cs) in &off {
        let first: Vec<&String> = cs.iter().take(8).collect();
        summary += &format!("  off ({k}): {} cars (first {first:?})\n", cs.len());
    }
    for (k, (w, c)) in &worst {
        summary += &format!("  worst {k}: {w:.4} m ({c})\n");
    }
    if let Some(p) = std::env::var_os("GT2_WHEEL_REPORT") {
        std::fs::write(p, format!("{summary}\n{report}")).expect("report");
    }
    println!("{summary}");
    assert!(cars > 0 && bad.is_empty(), "{summary}");
    if !legacy {
        assert!(off.is_empty(), "{summary}");
    }
}
