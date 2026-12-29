//! Censuses of GT4's draw passes, read from the disc image (run with `--ignored --nocapture`; needs the player's
//! disc, read only). The GT_Legacy side of legacy's `gt4-peek passes`:
//!
//! * `car_body_passes`: each car's body (CAR4 slot 2, models 0 and 1, the day walk) at `GT4_LOD` (default 0),
//!   grouped by class (mask, sheen, blend, add, decal, solid), ALPHA, FBMSK, PRIM.ABE,
//!   TEX0.TCC, depth write and the alpha test, with triangle counts and the texel alpha range (0..255, the GS alpha x
//!   2) of the textures drawn. `GT4_CARS`: car codes (default `ford0013,ford0015`); `GT4_VERBOSE=1`: one line per
//!   batch. `GT4_CARS=all` prints, per car, the share of triangles in each class instead.
//! * `course_alpha_tests`: the alpha test (ATE, ATST method and AREF, the fail mode) of every drawn batch of every
//!   course's model (slot 1), with batches and triangles per test and look, and how many opaque textured materials
//!   have texels the test cuts under the old 0.5 cut and under the test's own. `GT4_COURSES` limits the courses.
//!
//! * `GT4_DISC`: the disc image (the NTSC-U image).

use std::collections::BTreeMap;
use std::path::PathBuf;

use title_disc::image::Image;
use title_gt4::course;
use title_gt4::data;
use title_gt4::draw::gs::Tex0;
use title_gt4::draw::mdls::Set;
use title_gt4::draw::view::car4;
use title_gt4::draw::walk::{self, Batch, Look, Picks};
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

/// A batch's class.
fn class(b: &Batch) -> &'static str {
    let abe = b.prim.is_some_and(|p| p & (1 << 6) != 0);
    if b.gs.fbmask & 0x00FF_FFFF == 0x00FF_FFFF {
        "mask"
    } else if abe && (b.gs.alpha >> 4) & 3 == 1 {
        "sheen"
    } else if b.look() == Some(Look::Add) {
        "add"
    } else if abe {
        "blend"
    } else if b.gs.fbmask == 0xFF00_0000 {
        "decal"
    } else {
        "solid"
    }
}

/// The alpha test passes only full texels (GS alpha 0x80: GREATER 0x7F or GEQUAL 0x80 and up).
fn full_alpha_test(b: &Batch) -> bool {
    let g = &b.gs;
    g.ate && matches!(g.atst, (6, 0x7F..) | (5, 0x80..))
}

fn test_name(b: &Batch) -> String {
    let g = &b.gs;
    let m = [
        "NEVER", "ALWAYS", "LESS", "LEQUAL", "EQUAL", "GEQUAL", "GREATER", "NOTEQUAL",
    ];
    let f = match g.atest {
        Some(x) => format!(" fail{x}"),
        None => String::new(),
    };
    if g.ate {
        format!("{} 0x{:02X}{f}", m[usize::from(g.atst.0 & 7)], g.atst.1)
    } else {
        format!("off{f}")
    }
}

#[derive(Default)]
struct Row {
    batches: usize,
    tris: usize,
    amin: u8,
    amax: u8,
    textured: usize,
}

fn car_set(gt4: &Gt4Disc, code: &str) -> Option<Set> {
    let d = gt4.contents(&format!("{}{code}", data::CAR_LOD)).ok()?;
    let secs = car4(&d).ok()?;
    let s = secs.iter().find(|s| s.0 == 2 && &s.3 == b"MDLS")?;
    Set::car_body(d.get(s.1..s.1 + s.2)?.to_vec()).ok()
}

fn body_batches(set: &Set, lod: u8) -> Vec<(usize, Batch, Option<usize>)> {
    let mut out = Vec::new();
    for model in [0usize, 1] {
        if model >= usize::from(set.m.models) {
            continue;
        }
        let Ok((draws, _)) = walk::model_draws(set, model, lod, &Picks::new()) else {
            continue;
        };
        if let Ok(bs) = walk::draw_batches(set, &draws) {
            out.extend(bs.into_iter().map(|(b, s)| (model, b, s)));
        }
    }
    out
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn car_body_passes() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let lod: u8 = std::env::var("GT4_LOD").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let cars = std::env::var("GT4_CARS").unwrap_or_else(|_| "ford0013,ford0015".into());
    let verbose = std::env::var("GT4_VERBOSE").is_ok_and(|v| v == "1");
    if cars == "all" {
        println!(
            "car\ttris\tsolid\tblend\tadd\tsheen\tmask\tdecal\tblend zwrite on\tblend tcc1\tblend full-alpha test (tris)\t\
             its texels 0 / 1..254 / 255"
        );
        let mut cars_full = 0usize;
        for code in data::car_codes(&gt4) {
            let Some(set) = car_set(&gt4, &code) else {
                println!("{code}\tnot read");
                continue;
            };
            let mut by: BTreeMap<&str, usize> = BTreeMap::new();
            let (mut all, mut bz, mut bt, mut bf) = (0usize, 0usize, 0usize, 0usize);
            let mut texels = [0usize; 3];
            let mut seen = std::collections::BTreeSet::new();
            for (_, b, s) in body_batches(&set, lod) {
                let n = b.tris.len();
                all += n;
                let c = class(&b);
                *by.entry(c).or_default() += n;
                if c == "blend" {
                    if b.gs.zwrite {
                        bz += n;
                    }
                    let tcc = s
                        .zip(b.texture())
                        .and_then(|(s, t)| set.tex.get(s)?.entries.get(t).map(|&e| Tex0::of(e).tcc));
                    if tcc == Some(1) {
                        bt += n;
                    }
                    if full_alpha_test(&b) {
                        bf += n;
                        if let Some((s, t)) = s.zip(b.texture())
                            && seen.insert((s, t))
                            && let Some(p) = set.picture(s, t)
                        {
                            for x in p.rgba.chunks_exact(4) {
                                texels[match x[3] {
                                    0 => 0,
                                    255 => 2,
                                    _ => 1,
                                }] += 1;
                            }
                        }
                    }
                }
            }
            let pct = |n: usize| if all == 0 { 0.0 } else { 100.0 * n as f64 / all as f64 };
            let g = |k: &str| pct(by.get(k).copied().unwrap_or(0));
            cars_full += usize::from(bf > 0);
            println!(
                "{code}\t{all}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{bf}\t{} / {} / {}",
                g("solid"),
                g("blend"),
                g("add"),
                g("sheen"),
                g("mask"),
                g("decal"),
                pct(bz),
                pct(bt),
                texels[0],
                texels[1],
                texels[2]
            );
        }
        println!("cars with blend batches under a full-alpha test: {cars_full}");
        return;
    }
    for code in cars.split(',').map(str::trim) {
        let set = car_set(&gt4, code).expect("car body");
        println!("== {code} body, LOD {lod}");
        let mut rows: BTreeMap<String, Row> = BTreeMap::new();
        for (model, b, s) in body_batches(&set, lod) {
            let tex = s.zip(b.texture());
            let tcc = tex.and_then(|(s, t)| set.tex.get(s)?.entries.get(t).map(|&e| Tex0::of(e).tcc));
            let pic = tex.and_then(|(s, t)| set.picture(s, t));
            let (amin, amax) = pic.as_ref().map_or((0, 0), |p| {
                p.rgba
                    .chunks_exact(4)
                    .fold((255u8, 0u8), |(lo, hi), x| (lo.min(x[3]), hi.max(x[3])))
            });
            let abe = b.prim.is_some_and(|p| p & (1 << 6) != 0);
            let key = format!(
                "{:6} ALPHA 0x{:02X} FBMSK 0x{:08X} ABE {} TCC {} zwrite {} test {:16} {}",
                class(&b),
                b.gs.alpha,
                b.gs.fbmask,
                u8::from(abe),
                tcc.map_or("-".to_string(), |t| t.to_string()),
                if b.gs.zwrite { "on " } else { "off" },
                test_name(&b),
                if tex.is_some() { "textured" } else { "untextured" }
            );
            if verbose {
                let vc = b.verts.iter().filter_map(|v| v.c).map(|c| c[3]).max();
                let psm = tex
                    .and_then(|(s, t)| set.tex.get(s)?.entries.get(t).map(|&e| Tex0::of(e)))
                    .map(|t| format!("psm 0x{:02X} cpsm 0x{:02X}", t.psm, t.cpsm));
                // the share of texels at each GS alpha step (0x80 = 1.0)
                let hist = pic.as_ref().map(|p| {
                    let mut h = [0usize; 5];
                    for x in p.rgba.chunks_exact(4) {
                        h[match x[3] {
                            0 => 0,
                            1..=0x7F => 1,
                            0x80..=0xFD => 2,
                            0xFE => 3,
                            _ => 4,
                        }] += 1;
                    }
                    h
                });
                println!(
                    "  m{model} {key} tex {:?} {} tris {} texel alpha {amin}..{amax} [0, <128, <254, 254, 255] {:?} \
                     vertex alpha max {vc:?} box {:?}",
                    tex,
                    psm.unwrap_or_default(),
                    b.tris.len(),
                    hist,
                    {
                        // the batch's box, centimeters (x, y, z)
                        let end = |k: usize, f: fn(f32, f32) -> f32, i: f32| {
                            (b.verts.iter().map(|v| v.p[k]).fold(i, f) * 100.0).round() as i32
                        };
                        [0, 1, 2].map(|k| (end(k, f32::min, f32::MAX), end(k, f32::max, f32::MIN)))
                    }
                );
            }
            let r = rows.entry(key).or_insert(Row {
                amin: 255,
                ..Row::default()
            });
            r.batches += 1;
            r.tris += b.tris.len();
            if pic.is_some() {
                r.textured += 1;
                r.amin = r.amin.min(amin);
                r.amax = r.amax.max(amax);
            }
        }
        if verbose {
            // the blend textures' alpha in each paint (the paint file patches the set's pictures)
            let pat = gt4.contents(&format!("{}{code}.pat", data::CAR_LOD)).ok();
            let paints: Vec<Set> = pat
                .and_then(|p| walk::pat0(&p).ok())
                .map(|p| {
                    (0..usize::from(p.paints))
                        .filter_map(|k| Set::new(p.apply(&set.bytes, k).ok()?).ok())
                        .collect()
                })
                .unwrap_or_default();
            let mut texs: Vec<(usize, usize)> = body_batches(&set, lod)
                .iter()
                .filter(|(_, b, _)| class(b) == "blend")
                .filter_map(|(_, b, s)| s.zip(b.texture()))
                .collect();
            texs.sort_unstable();
            texs.dedup();
            for (s, t) in texs {
                for (k, ps) in paints.iter().enumerate() {
                    let Some(p) = ps.picture(s, t) else { continue };
                    let mut h = BTreeMap::new();
                    for x in p.rgba.chunks_exact(4) {
                        *h.entry(x[3] / 32 * 32).or_insert(0usize) += 1;
                    }
                    println!("  paint {k} texture {s}/{t}: alpha by 32s {h:?}");
                }
            }
        }
        for (k, r) in &rows {
            let a = if r.textured > 0 {
                format!("texel alpha {}..{}", r.amin, r.amax)
            } else {
                String::new()
            };
            println!("  {k}  batches {:4} tris {:6} {a}", r.batches, r.tris);
        }
    }
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn course_alpha_tests() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let only: Option<Vec<String>> = std::env::var("GT4_COURSES")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    // (test, look) -> (batches, triangles)
    let mut tests: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    // opaque textured (set, texture, keep) per course: has texels under 0x80 / under keep
    let (mut mats, mut cut_half, mut cut_keep, mut differ) = (0usize, 0usize, 0usize, 0usize);
    let mut per_course: Vec<(String, usize)> = Vec::new();
    let mut n = 0usize;
    for name in course::names(&gt4) {
        if only.as_ref().is_some_and(|o| !o.contains(&name)) {
            continue;
        }
        n += 1;
        let d = gt4.contents(&format!("{}{name}", course::CRS)).expect("course file");
        let secs = course::sections(&d).expect("sections");
        let ms = secs
            .iter()
            .find(|s| s.0 == course::SLOT_MODEL && &s.3 == b"MDLS")
            .expect("course model");
        let set = Set::course(d[ms.1..ms.1 + ms.2].to_vec()).expect("set");
        let pieces = course::road::pieces(&set).expect("pieces");
        let mut seen: BTreeMap<(usize, usize, u8), ()> = BTreeMap::new();
        let mut changed = 0usize;
        for p in &pieces {
            let look = p.look.map_or("left out", Look::name);
            let e = tests.entry((test_name(&p.batch), look.to_string())).or_default();
            e.0 += 1;
            e.1 += p.batch.tris.len();
            if p.look != Some(Look::Opaque) {
                continue;
            }
            let (Some(s), Some(t)) = (p.set, p.texture) else {
                continue;
            };
            let keep = p.batch.gs.keep_min();
            if seen.insert((s, t, keep), ()).is_some() {
                continue;
            }
            let Some(pic) = set.picture(s, t) else { continue };
            mats += 1;
            let half = pic.clear > 0;
            let own = keep > 0 && pic.rgba.chunks_exact(4).any(|x| x[3] < keep);
            // the texels whose kept / cut state changes
            let moved = pic
                .rgba
                .chunks_exact(4)
                .filter(|x| (x[3] < 0x80) != (keep > 0 && x[3] < keep))
                .count();
            cut_half += usize::from(half);
            cut_keep += usize::from(own);
            if moved > 0 {
                differ += 1;
                changed += moved;
            }
        }
        per_course.push((name, changed));
    }
    println!("courses: {n}");
    println!("alpha test\tlook\tbatches\ttriangles");
    for ((t, l), (b, k)) in &tests {
        println!("{t}\t{l}\t{b}\t{k}");
    }
    println!(
        "opaque textured materials (texture, keep): {mats}; cut at 0.5: {cut_half}; cut at their own test: {cut_keep}; \
         with texels that change: {differ}"
    );
    per_course.sort_by_key(|x| std::cmp::Reverse(x.1));
    println!("courses with the most texels that change (texels counted once per material):");
    for (c, k) in per_course.iter().take(25) {
        println!("  {c}\t{k}");
    }
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn car_materials() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let sdb = data::Specdb::open(&gt4).expect("SpecDB");
    let cars = std::env::var("GT4_CARS").unwrap_or_else(|_| "ford0013".into());
    for code in cars.split(',').map(str::trim) {
        let b = title_gt4::draw::car::from_disc(&gt4, &sdb, code).expect("car");
        println!("== {code}");
        let only_clear = std::env::var("GT4_CLEAR").is_ok_and(|v| v == "1");
        let clear = |ti: u32| match b.textures.textures.get(ti as usize).map(|t| &t.pixels) {
            Some(ovol::models::records::texture::Pixels::Palette { palettes, .. }) => {
                palettes.iter().all(|p| p.iter().all(|c| c[3] == 0))
            }
            _ => false,
        };
        for (i, m) in b.visual.body.materials.iter().enumerate() {
            if only_clear && !m.texture.as_ref().is_some_and(|t| clear(t.texture)) {
                continue;
            }
            println!(
                "  {i} {} alpha {:?} depth_write {:?} base {:?} vc {:?} tex {:?}",
                m.name,
                m.alpha,
                m.depth_write,
                m.base_color,
                m.vertex_color,
                m.texture.as_ref().map(|t| t.texture)
            );
        }
        for (i, t) in b.textures.textures.iter().enumerate().filter(|_| !only_clear) {
            let what = match &t.pixels {
                ovol::models::records::texture::Pixels::Palette { bits, palettes, .. } => {
                    let a: Vec<u8> = palettes
                        .first()
                        .map(|p| p.iter().map(|c| c[3]).collect())
                        .unwrap_or_default();
                    let mut a2 = a.clone();
                    a2.sort_unstable();
                    a2.dedup();
                    format!("palette {bits} bits, {} palettes, alphas {:?}", palettes.len(), a2)
                }
                ovol::models::records::texture::Pixels::Bc { format, .. } => format!("bc {format:?}"),
                _ => "other".into(),
            };
            println!("  texture {i} {} {}x{} {what}", t.name, t.width, t.height);
        }
    }
}

/// A drawn batch's full state, for grouping.
fn state_key(set: &Set, b: &Batch, s: Option<usize>) -> String {
    let tex = s.zip(b.texture());
    let raw = tex.and_then(|(s, t)| set.tex.get(s)?.entries.get(t).copied());
    let t0 = raw.map(Tex0::of);
    let tfx = raw.map_or("-".to_string(), |e| ((e >> 35) & 3).to_string());
    let p = b.prim.unwrap_or(0xFFFF);
    let va = {
        let a: Vec<u8> = b.verts.iter().filter_map(|v| v.c).map(|c| c[3]).collect();
        match (a.iter().min(), a.iter().max()) {
            (Some(lo), Some(hi)) => format!("va {lo:02X}..{hi:02X}"),
            _ => "va -".into(),
        }
    };
    format!(
        "{:6} TFX {tfx} ALPHA 0x{:02X} FIX 0x{:02X} FBMSK 0x{:08X} PRIM {} TME {} ABE {} TCC {} psm {} zw {} test {} {va} normals {}",
        class(b),
        b.gs.alpha,
        b.gs.fix,
        b.gs.fbmask,
        if p == 0xFFFF {
            "-".to_string()
        } else {
            format!("0x{p:03X}")
        },
        (p >> 4) & 1,
        (p >> 6) & 1,
        t0.map_or("-".to_string(), |t| t.tcc.to_string()),
        t0.map_or("-".to_string(), |t| format!("0x{:02X}/0x{:02X}", t.psm, t.cpsm)),
        u8::from(b.gs.zwrite),
        test_name(b),
        b.verts.iter().any(|v| v.n.is_some())
    )
}

/// What a drawn textured batch loses as the converter draws it: `all-clear` (every texel alpha 0), `blend-zero`
/// (blended, every texel 0: same), `cut-all` (opaque, every texel under its keep), `cut-some`.
fn loss(b: &Batch, pic: &title_gt4::draw::gs::Picture, look: Look, keep: u8) -> Option<&'static str> {
    let a = || pic.rgba.chunks_exact(4).map(|x| x[3]);
    if a().all(|x| x == 0) {
        return Some(if look == Look::Opaque {
            "all-clear opaque"
        } else {
            "all-clear blend"
        });
    }
    if look == Look::Opaque && keep > 0 {
        if a().all(|x| x < keep) {
            return Some("cut-all");
        }
        // half the texels or more cut
        if 2 * a().filter(|&x| x < keep).count() >= pic.rgba.len() / 4 {
            return Some("cut-half");
        }
    }
    let _ = b;
    None
}

#[derive(Default)]
struct LossRow {
    batches: usize,
    tris: usize,
    /// Triangles whose centroid texel is dropped (opaque: under the keep; blended: alpha 0).
    cut_tris: usize,
    items: std::collections::BTreeSet<String>,
    example: String,
}

fn print_losses(rows: &BTreeMap<(String, String), LossRow>) {
    let (mut tris, mut cut) = (0usize, 0usize);
    for ((l, k), r) in rows {
        tris += r.tris;
        cut += r.cut_tris;
        println!(
            "{l}\t{k}\tbatches {}\ttris {}\tcentroid cut {}\titems {}\te.g. {}",
            r.batches,
            r.tris,
            r.cut_tris,
            r.items.len(),
            r.example
        );
    }
    println!("total: tris {tris} centroid cut {cut}");
}

/// Every drawn textured batch that the converter's alpha rule draws (mostly) clear, grouped by its full GS state:
/// cars (body LOD 0, the converter's keep) then courses (`GT4_LOSS=cars|courses|both`, default both).
#[test]
#[ignore = "needs a GT4 disc image"]
fn clear_batches() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let which = std::env::var("GT4_LOSS").unwrap_or_else(|_| "both".into());
    let old = std::env::var("GT4_RULE").is_ok_and(|v| v == "old");
    let add = |rows: &mut BTreeMap<(String, String), LossRow>,
               item: &str,
               set: &Set,
               b: &Batch,
               s: Option<usize>,
               course: bool| {
        let Some(base) = b.look() else { return };
        // the rule before gt4-alpha (courses cut at 0.5, no split; cars at their own test, no split), or now
        let (look, keep, copy) = if old {
            (
                base,
                if course && base == Look::Opaque {
                    0x80
                } else {
                    b.gs.keep_min()
                },
                false,
            )
        } else if let Some(sp) = b.full_split() {
            (Look::Opaque, sp.keep, sp.fail_blends)
        } else {
            (base, b.gs.keep_min(), false)
        };
        let Some((si, t)) = s.zip(b.texture()) else { return };
        let Some(pic) = set.picture(si, t) else { return };
        // (a split card's partly clear texels are drawn by its blended copy)
        let drop = |a: u8| {
            if look == Look::Opaque && !copy {
                keep > 0 && a < keep
            } else {
                a == 0
            }
        };
        let cut = b
            .tris
            .iter()
            .filter(|t| {
                let c = t.iter().fold([0f32; 2], |c, &i| {
                    let uv = b.verts[i as usize].uv;
                    [c[0] + uv[0] / 3.0, c[1] + uv[1] / 3.0]
                });
                let x = ((c[0].rem_euclid(1.0) * pic.w as f32) as u32).min(pic.w - 1);
                let y = ((c[1].rem_euclid(1.0) * pic.h as f32) as u32).min(pic.h - 1);
                drop(pic.rgba[(4 * (y * pic.w + x) + 3) as usize])
            })
            .count();
        let l = match loss(b, &pic, look, keep) {
            Some(l) => l,
            None if cut > 0 => "faces cut",
            None => return,
        };
        let r = rows.entry((l.to_string(), state_key(set, b, s))).or_default();
        r.batches += 1;
        r.tris += b.tris.len();
        r.cut_tris += cut;
        if r.items.insert(item.to_string()) && r.example.is_empty() {
            r.example = format!("{item} {si}/{t}");
        }
    };
    if which != "courses" {
        let mut rows = BTreeMap::new();
        for code in data::car_codes(&gt4) {
            let Some(set) = car_set(&gt4, &code) else { continue };
            for (_, b, s) in body_batches(&set, 0) {
                add(&mut rows, &code, &set, &b, s, false);
            }
        }
        println!("== cars");
        print_losses(&rows);
    }
    if which != "cars" {
        let mut rows = BTreeMap::new();
        let only: Option<Vec<String>> = std::env::var("GT4_COURSES")
            .ok()
            .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
        for name in course::names(&gt4) {
            if only.as_ref().is_some_and(|o| !o.contains(&name)) {
                continue;
            }
            let d = gt4.contents(&format!("{}{name}", course::CRS)).expect("course file");
            let secs = course::sections(&d).expect("sections");
            let Some(ms) = secs.iter().find(|s| s.0 == course::SLOT_MODEL && &s.3 == b"MDLS") else {
                continue;
            };
            let set = Set::course(d[ms.1..ms.1 + ms.2].to_vec()).expect("set");
            for p in course::road::pieces(&set).expect("pieces") {
                add(&mut rows, &name, &set, &p.batch, p.set, true);
            }
        }
        println!("== courses");
        print_losses(&rows);
    }
}

/// Untextured blended batches whose vertices are all black with alpha under 0x80 (the light-shadow hull the earlier
/// port left out), per model, over every car's body LOD 0: cars, batches, triangles, and the vertex
/// alpha range.
#[test]
#[ignore = "needs a GT4 disc image"]
fn car_shadow_hulls() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    // model -> (cars, batches, tris, alpha lo, alpha hi, rgb max)
    let mut by: BTreeMap<usize, (usize, usize, usize, u8, u8, u8)> = BTreeMap::new();
    let mut other_untextured_blend = 0usize;
    let mut model1_other = 0usize;
    let mut cars = 0usize;
    for code in data::car_codes(&gt4) {
        let Some(set) = car_set(&gt4, &code) else { continue };
        let mut seen = std::collections::BTreeSet::new();
        let mut any = false;
        for (model, b, s) in body_batches(&set, 0) {
            if b.look() != Some(Look::Blend) || s.zip(b.texture()).is_some() {
                if model == 1 && b.look().is_some() {
                    model1_other += 1;
                }
                continue;
            }
            let cs: Vec<[u8; 4]> = b.verts.iter().filter_map(|v| v.c).collect();
            let hull = !cs.is_empty()
                && cs.len() == b.verts.len()
                && cs.iter().all(|c| c[0] <= 8 && c[1] <= 8 && c[2] <= 8 && c[3] < 0x80);
            if !hull {
                other_untextured_blend += 1;
                continue;
            }
            any = true;
            let e = by.entry(model).or_insert((0, 0, 0, 255, 0, 0));
            if seen.insert(model) {
                e.0 += 1;
            }
            e.1 += 1;
            e.2 += b.tris.len();
            for c in &cs {
                e.3 = e.3.min(c[3]);
                e.4 = e.4.max(c[3]);
                e.5 = e.5.max(c[0].max(c[1]).max(c[2]));
            }
        }
        cars += usize::from(any);
    }
    println!("cars with a hull: {cars}");
    for (m, (c, b, t, lo, hi, rgb)) in &by {
        println!("model {m}: cars {c} batches {b} tris {t} vertex alpha 0x{lo:02X}..0x{hi:02X} rgb max {rgb}");
    }
    println!(
        "other untextured blend batches: {other_untextured_blend}; other drawn batches in model 1: {model1_other}"
    );
}

/// A car's body switches (`GT4_CARS`, default ford0013): per model, each switch variable and case, the triangles
/// the walk draws with that case picked (the others at case 0), against case 0.
#[test]
#[ignore = "needs a GT4 disc image"]
fn car_switches() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let cars = std::env::var("GT4_CARS").unwrap_or_else(|_| "ford0013".into());
    for code in cars.split(',').map(str::trim) {
        let set = car_set(&gt4, code).expect("car body");
        println!("== {code}: {} models, {} shapes", set.m.models, set.m.shapes.len());
        for model in 0..usize::from(set.m.models) {
            let tris = |p: &Picks| -> usize {
                walk::model_draws(&set, model, 0, p)
                    .and_then(|(d, _)| walk::draw_batches(&set, &d))
                    .map(|bs| bs.iter().map(|(b, _)| b.tris.len()).sum())
                    .unwrap_or(0)
            };
            let (_, sw) = walk::model_draws(&set, model, 0, &Picks::new()).expect("walk");
            println!(
                "  model {model}: case 0 everywhere: {} tris; switches {sw:?}",
                tris(&Picks::new())
            );
            for (var, nc) in sw {
                for k in 1..nc {
                    let mut p = Picks::new();
                    p.insert(var, k);
                    println!("    var {var} case {k}: {} tris", tris(&p));
                }
            }
        }
    }
}
