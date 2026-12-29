//! GT2's drawing records built from a disc image, compared with a converted OVol (run with `--ignored`; needs the
//! player's disc, read only, and the OVol, read only):
//!
//! * `GT2_DISC`: the disc image (the US Simulation v1.0 image);
//! * `GT2_OVOL`: the v2 OVol to compare with (default `~/.cache/gt-legacy/ovol-v2-1203b`);
//! * `GT2_CARS`: only these car codes (comma separated); `GT2_REPORT`: a file for the per-item report.
//!
//! Each car's visual and texture set must encode to the same bytes as the OVol's; the test prints the counts and
//! the first differing line of each car that differs.
//!
//! The cars are built under the earlier port's wheel rule (`WheelRule::Legacy`: the tire's middle at the stored x, one
//! two-sided tread material per strip), which is what the converted OVol holds; the installer uses GT2's garage
//! rule (`WheelRule::Garage`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks, encode_blocks};
use title_disc::disc::{DiscFiles, InMemory};
use title_disc::image::Image;
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::car::Car;
use ovol::models::records::texture::TexSet;
use title_gt2::draw::car;
use title_gt2::vol::Gt2Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

fn ovol_path() -> PathBuf {
    std::env::var_os("GT2_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"))
}

fn record<T: Codec>(o: &Ovol, id: &str, kind: Kind) -> Option<T> {
    let k = Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    };
    let u = o.unpacked(&k)?.ok()?;
    decode_blocks::<T>(&u, id).ok()
}

/// The first line where two records' pretty `Debug` text differs, with its field path (the lines that open a
/// field above it).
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

/// The parts of a visual compared one by one (for the report: which part differs).
fn parts_differing(a: &car::CarDrawing, want: &Car, tex: &TexSet) -> Vec<&'static str> {
    let mut v = Vec::new();
    let enc = |x: &dyn Fn() -> Result<Vec<u8>, ovol::format::Error>| x().unwrap_or_default();
    let (g, w) = (&a.visual, &want.visual);
    if enc(&|| encode_blocks(&g.lods)) != enc(&|| encode_blocks(&w.lods)) {
        v.push("lods");
    }
    if enc(&|| encode_blocks(&g.body.meshes)) != enc(&|| encode_blocks(&w.body.meshes)) {
        v.push("body.meshes");
    }
    if enc(&|| encode_blocks(&g.body.materials)) != enc(&|| encode_blocks(&w.body.materials)) {
        v.push("body.materials");
    }
    if enc(&|| encode_blocks(&g.body.parts)) != enc(&|| encode_blocks(&w.body.parts)) {
        v.push("body.parts");
    }
    if enc(&|| encode_blocks(&g.night)) != enc(&|| encode_blocks(&w.night)) {
        v.push("night");
    }
    if enc(&|| encode_blocks(&g.paints)) != enc(&|| encode_blocks(&w.paints)) {
        v.push("paints");
    }
    if enc(&|| encode_blocks(&g.wheels)) != enc(&|| encode_blocks(&w.wheels)) {
        v.push("wheels");
    }
    if enc(&|| encode_blocks(&a.textures)) != enc(&|| encode_blocks(tex)) {
        v.push("textures");
    }
    v
}

/// One item's outcome: its code, the parts that differ (or why it was not compared), the first differing line.
type Outcome = (String, Result<Vec<&'static str>, String>, Option<String>);

#[test]
#[ignore = "needs a GT2 disc image and a converted OVol"]
fn cars_match_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    let mut shared = car::Shared::read(&gt2).expect("executable and crstim.arc");
    // the converted OVol holds the earlier port's wheels (the stored x, two-sided treads): build them that way
    shared.wheels = car::WheelRule::Legacy;
    let only: Option<Vec<String>> = std::env::var("GT2_CARS")
        .ok()
        .map(|s| s.split(',').map(str::to_string).collect());
    let codes: Vec<String> = car::codes(&gt2)
        .into_iter()
        .filter(|c| only.as_ref().is_none_or(|o| o.contains(c)))
        .collect();
    // the cars' files in memory (the image reader is single-threaded), then the cars on several threads
    let mut files = BTreeMap::new();
    for c in &codes {
        for ext in ["cdo", "cdp", "cno", "cnp"] {
            let p = format!("carobj/{c}.{ext}.gz");
            if let Some(b) = gt2.file(&p) {
                files.insert(p, b);
            }
        }
    }
    let mem = InMemory(files);
    let threads = std::env::var("GT2_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4usize);
    let per = codes.len().div_ceil(threads.max(1)).max(1);
    let results: Vec<Outcome> = std::thread::scope(|s| {
        let hs: Vec<_> = codes
            .chunks(per)
            .map(|chunk| {
                let (mem, shared) = (&mem, &shared);
                s.spawn(move || {
                    let o = Ovol::open(&ovol_path()).expect("OVol");
                    let mut out = Vec::new();
                    for c in chunk {
                        let id = format!("gt2-{c}");
                        let got = match car::car(mem, shared, c) {
                            Ok(g) => g,
                            Err(e) => {
                                out.push((c.clone(), Err(e.0), None));
                                continue;
                            }
                        };
                        let (Some(want), Some(tex)) = (
                            record::<Car>(&o, &id, Kind::Car),
                            record::<TexSet>(&o, &id, Kind::TexSet),
                        ) else {
                            out.push((c.clone(), Err("not in the OVol".into()), None));
                            continue;
                        };
                        let diff = parts_differing(&got, &want, &tex);
                        let line = (!diff.is_empty()).then(|| {
                            if diff[0] == "textures" {
                                first_diff(&format!("{:#?}", got.textures), &format!("{tex:#?}"))
                            } else {
                                first_diff(&format!("{:#?}", got.visual), &format!("{:#?}", want.visual))
                            }
                        });
                        out.push((c.clone(), Ok(diff), line));
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().expect("worker")).collect()
    });
    let mut report = String::new();
    let (mut same, mut differ, mut failed) = (0, 0, 0);
    let mut by_part: BTreeMap<&str, usize> = BTreeMap::new();
    for (c, r, line) in &results {
        match r {
            Ok(d) if d.is_empty() => same += 1,
            Ok(d) => {
                differ += 1;
                for p in d {
                    *by_part.entry(p).or_default() += 1;
                }
                report += &format!("{c}: differs in {d:?}: {}\n", line.as_deref().unwrap_or(""));
            }
            Err(e) => {
                failed += 1;
                report += &format!("{c}: {e}\n");
            }
        }
    }
    let head = format!(
        "cars: {} built, {same} identical, {differ} differing, {failed} failed; differing parts {by_part:?}\n",
        results.len()
    );
    if let Some(p) = std::env::var_os("GT2_REPORT") {
        std::fs::write(p, format!("{head}{report}")).expect("report");
    }
    print!("{head}{}", report.lines().take(40).collect::<Vec<_>>().join("\n"));
    println!();
    assert_eq!(differ + failed, 0, "{head}");
}
