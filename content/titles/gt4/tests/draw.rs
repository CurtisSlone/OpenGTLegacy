//! GT4's drawing records built from the disc image, compared with the converted OVol (run with `--ignored`; needs the
//! player's disc and the OVol, both read only):
//!
//! * `GT4_DISC`: the disc image (the NTSC-U image);
//! * `GT4_REF`: the converted OVol's `gt4` volume (default `~/.cache/gt-legacy/ovol-v2-1203b/gt4`);
//! * `GT4_CARS`: only these car codes (comma separated); `GT4_SHOW`: differing cars shown per part (default 3).
//!
//! Each car's visual and texture set are compared part by part (encoded bytes); the test prints the counts per part
//! and, for the first differing cars of each part, the first differing line of the two records' `Debug` text.
//!
//! The cars are built under the wheel rule of the earlier port's adapter 13 (`WheelRule::Legacy13`: the wheel's face on
//! the half tread, the centers 0.165 m over the origin), the one the reference holds; the install uses the game's
//! (`content/titles/gt4/tests/wheels.rs` checks it).
//!
//! One accepted difference: a wheel's `parts` list every instance under the wheel's node (rim, tire, brake parts),
//! where the reference lists the ones the earlier port's mismatched node numbering put under it.
//! The wheels are compared with their parts set aside; the parts must hold the reference's and name
//! only wheel pieces.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::{Car, Wheel};
use ovol::models::records::texture::TexSet;
use title_gt4::data;
use title_gt4::draw::car;
use title_gt4::vol::Gt4Disc;

/// The instance names under a wheel's node.
const WHEEL_PIECES: [&str; 4] = ["rim", "tire", "brake", "brake_glow"];

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

fn reference() -> Volume {
    let p = std::env::var_os("GT4_REF").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/ovol-v2-1203b/gt4")
    });
    Volume::open(&p).expect("reference volume")
}

fn record<T: Codec>(v: &Volume, id: &str, kind: Kind) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let u = v.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// The first line where two records' pretty `Debug` text differs, with the field path above it.
fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let n = la.iter().zip(&lb).take_while(|(x, y)| x == y).count();
    let mut path = Vec::new();
    let mut depth = usize::MAX;
    for l in la[..n].iter().rev() {
        let d = l.len() - l.trim_start().len();
        if d < depth && l.trim_end().ends_with(['{', '[', '(']) {
            path.push(l.trim());
            depth = d;
        }
    }
    path.reverse();
    format!(
        "line {n}: {} | got {:?} want {:?}",
        path.join(" > "),
        la.get(n).map(|s| s.trim()),
        lb.get(n).map(|s| s.trim())
    )
}

/// A part's two `Debug` texts, made only when the part differs.
type Diff<'a> = Box<dyn Fn() -> (String, String) + 'a>;

fn enc<T: Codec>(v: &T) -> Vec<u8> {
    encode_blocks(v).unwrap_or_default()
}

#[test]
#[ignore = "needs a GT4 disc image and the converted OVol"]
fn car_drawing_matches_the_reference() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let sdb = data::Specdb::open(&gt4).expect("SpecDB");
    let refv = reference();
    let only: Option<Vec<String>> = std::env::var("GT4_CARS")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let show: usize = std::env::var("GT4_SHOW").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut shown: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut all_same = 0usize;
    let mut n = 0usize;
    for code in data::car_codes(&gt4) {
        if only.as_ref().is_some_and(|o| !o.contains(&code)) {
            continue;
        }
        n += 1;
        let id = data::car_id(&code);
        let rows = car::CarRows {
            rule: car::WheelRule::Legacy13,
            ..sdb.draw_rows(&code)
        };
        let built = match car::from_disc_with(&gt4, &code, &rows) {
            Ok(b) => b,
            Err(e) => {
                println!("E\t{code}\t{}", e.0);
                *counts.entry("not built".into()).or_default() += 1;
                continue;
            }
        };
        let (Some(rc), Some(rt)) = (
            record::<Car>(&refv, &id, Kind::Car),
            record::<TexSet>(&refv, &id, Kind::TexSet),
        ) else {
            *counts.entry("reference has no car or texset".into()).or_default() += 1;
            continue;
        };
        let (g, w) = (&built.visual, &rc.visual);
        let bare = |ws: &[Wheel]| {
            ws.iter()
                .map(|x| Wheel {
                    parts: Vec::new(),
                    ..x.clone()
                })
                .collect::<Vec<_>>()
        };
        let (gw, ww) = (bare(&g.wheels), bare(&w.wheels));
        let wheel_parts_ok = g.wheels.len() == w.wheels.len()
            && g.wheels.iter().zip(&w.wheels).all(|(a, b)| {
                b.parts.iter().all(|p| a.parts.contains(p))
                    && a.parts.iter().all(|&p| {
                        g.body
                            .parts
                            .get(p as usize)
                            .is_some_and(|i| WHEEL_PIECES.contains(&i.name.as_str()))
                    })
            });
        if g.wheels != w.wheels && wheel_parts_ok && gw == ww {
            *counts
                .entry("wheels.parts accepted (every instance)".into())
                .or_default() += 1;
        }
        let parts: Vec<(&'static str, bool, Diff)> = vec![
            (
                "lods",
                enc(&g.lods) == enc(&w.lods),
                Box::new(|| (format!("{:#?}", g.lods), format!("{:#?}", w.lods))),
            ),
            (
                "body.meshes",
                enc(&g.body.meshes) == enc(&w.body.meshes),
                Box::new(|| (format!("{:#?}", g.body.meshes), format!("{:#?}", w.body.meshes))),
            ),
            (
                "body.materials",
                enc(&g.body.materials) == enc(&w.body.materials),
                Box::new(|| (format!("{:#?}", g.body.materials), format!("{:#?}", w.body.materials))),
            ),
            (
                "body.parts",
                enc(&g.body.parts) == enc(&w.body.parts),
                Box::new(|| (format!("{:#?}", g.body.parts), format!("{:#?}", w.body.parts))),
            ),
            (
                "paints",
                enc(&g.paints) == enc(&w.paints),
                Box::new(|| (format!("{:#?}", g.paints), format!("{:#?}", w.paints))),
            ),
            (
                "wheels",
                enc(&gw) == enc(&ww),
                Box::new(|| (format!("{:#?}", gw), format!("{:#?}", ww))),
            ),
            (
                "wheels.parts hold the reference's",
                wheel_parts_ok,
                Box::new(|| (format!("{:#?}", g.wheels), format!("{:#?}", w.wheels))),
            ),
            (
                "lights",
                enc(&g.lights) == enc(&w.lights),
                Box::new(|| (format!("{:#?}", g.lights), format!("{:#?}", w.lights))),
            ),
            (
                "night",
                enc(&g.night) == enc(&w.night),
                Box::new(|| (format!("{:#?}", g.night), format!("{:#?}", w.night))),
            ),
            (
                "placement",
                enc(&g.placement) == enc(&w.placement),
                Box::new(|| (format!("{:#?}", g.placement), format!("{:#?}", w.placement))),
            ),
            (
                "texset",
                enc(&built.textures) == enc(&rt),
                Box::new(|| {
                    let names = |t: &TexSet| {
                        t.textures
                            .iter()
                            .map(|x| format!("{} {}x{} {}", x.name, x.width, x.height, x.mips))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    let (a, b) = (names(&built.textures), names(&rt));
                    if a == b {
                        (format!("{:#?}", built.textures), format!("{:#?}", rt))
                    } else {
                        (a, b)
                    }
                }),
            ),
        ];
        let mut same = true;
        for (name, eq, diff) in &parts {
            *counts
                .entry(format!("{name} {}", if *eq { "identical" } else { "differs" }))
                .or_default() += 1;
            if !eq {
                same = false;
                let s = shown.entry(name).or_default();
                if *s < show {
                    *s += 1;
                    let (a, b) = diff();
                    println!("D\t{code}\t{name}\t{}", first_diff(&a, &b));
                }
            }
        }
        all_same += usize::from(same);
    }
    for (k, v) in &counts {
        println!("C\t{k}\t{v}");
    }
    println!("{n} cars built, {all_same} with every part identical");
    assert!(n > 0);
    assert_eq!(all_same, n, "every built car identical to the reference, part for part");
}
