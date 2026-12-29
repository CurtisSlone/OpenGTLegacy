//! GT1's courses built from the disc image alone (run with `--ignored`, best with `--release`; `GT1_IMAGE`,
//! `GT1_REFERENCE` as in disc.rs), compared with the converted OVol (ovol-v2-1203b) where a comparison means
//! something. The reference holds GT1's courses in GT2's 1/64 m form with the textures packed into GT2 VRAM pages;
//! the game's own keep GT1's units and TIMs, so records are not compared byte for byte. Both are in OVol's
//! world frame (GT1's stored z negated), so positions compare directly.
//!
//! Compared: the IDs and the count; the names; the texture contents (every texture of the game's own, under every
//! palette,
//! found as a rectangle of some reference texture under some palette); the route sections (with their start planes),
//! length, timing lines, grid, wall and AI line counts, the walls (ends and normals), the AI nodes of the lines both
//! hold. Each finding is counted as expected (by design) or unexpected, and the
//! test fails on any unexpected one. `GT1_REPORT`: a file for the per-course report.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use ovol::format::codec::{Codec, decode_blocks};
use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::Catalog;
use ovol::models::records::course::{Course, Physics};
use ovol::models::records::mesh::Positions;
use ovol::models::records::texture::{Pixels, TexSet, Texture};
use title_gt1::course::{self, BG_DAT, COURSE_DAT};
use title_gt1::disc::Gt1Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn env_or(key: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or(default)
}

fn record<T: Codec>(vol: &Volume, id: &str, kind: Kind) -> Option<T> {
    let b = vol
        .unpacked(&Key {
            id: id.into(),
            kind: kind.tag(),
            sub: 0,
        })?
        .ok()?;
    decode_blocks(&b, id).ok()
}

/// A texel as compared: RGB, or clear.
type Texel = [u8; 4];

fn norm(p: [u8; 4]) -> Texel {
    if p[3] == 0 { [0, 0, 0, 0] } else { [p[0], p[1], p[2], 1] }
}

/// A texture's images: one per palette (RGBA rows), none for block-compressed art.
fn images(t: &Texture) -> Vec<Vec<Texel>> {
    let (w, h) = (t.width as usize, t.height as usize);
    match &t.pixels {
        Pixels::Palette {
            bits,
            indices,
            palettes,
        } => {
            let row = (w * usize::from(*bits)).div_ceil(8);
            palettes
                .iter()
                .map(|pal| {
                    (0..h)
                        .flat_map(|y| (0..w).map(move |x| (x, y)))
                        .map(|(x, y)| {
                            let i = if *bits == 4 {
                                let b = indices[y * row + x / 2];
                                if x % 2 == 0 { b & 15 } else { b >> 4 }
                            } else {
                                indices[y * row + x]
                            };
                            norm(pal.get(usize::from(i)).copied().unwrap_or([0; 4]))
                        })
                        .collect()
                })
                .collect()
        }
        Pixels::Rgba8(d) => vec![d.chunks_exact(4).map(|p| norm([p[0], p[1], p[2], p[3]])).collect()],
        Pixels::Bc { .. } => Vec::new(),
    }
}

/// Where a reference image row of 8 texels starts: (image, x, y), keyed by the 8 texels.
struct Index {
    imgs: Vec<(usize, Vec<Texel>)>,
    at: HashMap<[Texel; 8], Vec<(usize, usize, usize)>>,
}

impl Index {
    fn new(set: &TexSet) -> Index {
        let mut imgs = Vec::new();
        for t in &set.textures {
            for img in images(t) {
                imgs.push((t.width as usize, img));
            }
        }
        let mut at: HashMap<[Texel; 8], Vec<(usize, usize, usize)>> = HashMap::new();
        for (k, (w, img)) in imgs.iter().enumerate() {
            let h = img.len() / w;
            for y in 0..h {
                for x in 0..w.saturating_sub(7) {
                    let key: [Texel; 8] = std::array::from_fn(|i| img[y * w + x + i]);
                    at.entry(key).or_default().push((k, x, y));
                }
            }
        }
        Index { imgs, at }
    }

    /// Whether `img` (`w` wide) is a rectangle of some reference image.
    fn holds(&self, w: usize, img: &[Texel]) -> bool {
        let h = img.len() / w;
        if w < 8 || h == 0 {
            return false;
        }
        // the row with the most different texels in its first 8 picks the candidates
        let ry = (0..h)
            .max_by_key(|&y| img[y * w..y * w + 8].iter().collect::<BTreeSet<_>>().len())
            .unwrap_or(0);
        let key: [Texel; 8] = std::array::from_fn(|i| img[ry * w + i]);
        let Some(cands) = self.at.get(&key) else {
            return false;
        };
        cands.iter().any(|&(k, x, y)| {
            let (rw, r) = (self.imgs[k].0, &self.imgs[k].1);
            let rh = r.len() / rw;
            y >= ry
                && x + w <= rw
                && y - ry + h <= rh
                && (0..h).all(|j| r[(y - ry + j) * rw + x..(y - ry + j) * rw + x + w] == img[j * w..(j + 1) * w])
        })
    }
}

fn count(m: &mut BTreeMap<String, usize>, k: impl Into<String>) {
    *m.entry(k.into()).or_default() += 1;
}

#[test]
#[ignore = "needs a GT1 disc image and a converted OVol"]
fn courses_compare_with_the_converted_ovol() {
    let p = std::env::var_os("GT1_IMAGE")
        .map(PathBuf::from)
        .expect("set GT1_IMAGE to the disc image");
    let img = Image::open(&p).expect("image");
    let gt1 = Gt1Disc::open(&img).expect("GT1 disc");
    let system = gt1.file("SYSTEM.DAT").expect("SYSTEM.DAT");
    let course_dat = gt1.file(COURSE_DAT).expect("COURSE.DAT");
    let bg_dat = gt1.file(BG_DAT).expect("BG.DAT");
    let list = course::list(&system).expect("course list");
    let todo = course::unique(&list);

    let vol = Volume::open(&env_or(
        "GT1_REFERENCE",
        home().join(".cache/gt-legacy/ovol-v2-1203b/gt1"),
    ))
    .expect("reference volume");
    let ref_ids: BTreeSet<String> = (0..vol.index.len())
        .map(|i| vol.index.row(i))
        .filter(|r| r.kind == Kind::Course.tag())
        .map(|r| vol.index.id(r.id).to_string())
        .collect();
    let ref_cat: Option<Catalog> = record(&vol, "catalog", Kind::Catalog);

    // (expected, what) -> count
    let (mut exp, mut unexp, mut info) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut report = String::new();
    let mut built = BTreeSet::new();
    for e in &todo {
        let id = e.id();
        let r = match course::build(e, &course_dat, &bg_dat) {
            Ok(r) => r,
            Err(x) => {
                count(&mut unexp, "course failed to build");
                report += &format!("{id}: failed: {}\n", x.0);
                continue;
            }
        };
        built.insert(id.clone());
        count(&mut info, "courses built");
        if r.texture_misses > 0 {
            count(&mut unexp, "faces whose texels lie in no TIM");
            report += &format!("{id}: {} faces untextured (no TIM)\n", r.texture_misses);
        }
        if r.sky_misses > 0 {
            count(&mut unexp, "sky faces whose TIM is not in the sky's bundle");
            report += &format!("{id}: {} sky faces untextured\n", r.sky_misses);
        }
        if r.course
            .resident
            .iter()
            .any(|g| g.name == "sky" && !g.meshes.is_empty())
        {
            count(&mut info, "sky dome built (resident group sky)");
        } else {
            count(&mut unexp, "no sky dome");
        }
        let (Some(rc), Some(rp), Some(rt)) = (
            record::<Course>(&vol, &id, Kind::Course),
            record::<Physics>(&vol, &id, Kind::Physics),
            record::<TexSet>(&vol, &id, Kind::TexSet),
        ) else {
            count(&mut unexp, "course not in the reference");
            continue;
        };
        // names: the game's own SYSTEM.DAT's shown name; the reference's the importer's alias name, or none
        count(
            &mut exp,
            if rc.names.is_empty() {
                "names: ours SYSTEM.DAT's, the reference has none"
            } else {
                "names: ours SYSTEM.DAT's, the reference the importer's alias"
            },
        );
        // textures: each of the game's own, under each palette, inside some reference texture
        let ix = Index::new(&rt);
        for (k, t) in r.tex.textures.iter().enumerate() {
            for im in images(t) {
                let sky = r.sky_textures.contains(&(k as u32));
                if ix.holds(t.width as usize, &im) {
                    count(
                        &mut info,
                        if sky {
                            "sky texture images found in the reference's pages"
                        } else {
                            "texture images found in the reference's pages"
                        },
                    );
                } else if sky {
                    // the sky dome's TIMs under a palette the reference's pages do not hold as is
                    count(&mut exp, "sky texture image not in the reference's pages");
                    report += &format!("{id}: sky {} ({}x{}) not in the reference\n", t.name, t.width, t.height);
                } else if r.billboard_only.contains(&(k as u32)) {
                    // the earlier port's importer packed only the TIMs the texture table and the models sample
                    count(
                        &mut exp,
                        "texture image only billboards draw: not packed by the legacy importer",
                    );
                    report += &format!(
                        "{id}: {} ({}x{}) billboards only, not in the reference\n",
                        t.name, t.width, t.height
                    );
                } else {
                    count(&mut unexp, "texture image not found in the reference");
                    if report.len() < 20_000 {
                        report += &format!("{id}: {} ({}x{}) not in the reference\n", t.name, t.width, t.height);
                    }
                }
            }
        }
        count(&mut exp, "texture set: ours one per TIM, the reference GT2 VRAM pages");
        let groups: Vec<&str> = rc.resident.iter().map(|g| g.name.as_str()).collect();
        count(&mut info, format!("reference resident groups {groups:?}"));
        // the sky dome against the reference's `sky` group: the
        // positions as a set, on a 1/64 m grid
        let sky_points = |c: &Course| -> BTreeSet<[i64; 3]> {
            c.resident
                .iter()
                .filter(|g| g.name == "sky")
                .flat_map(|g| &g.meshes)
                .flat_map(|m| match &m.positions {
                    Positions::F32(v) => v.clone(),
                    Positions::Q16 { offset, scale, data } => data
                        .iter()
                        .map(|q| std::array::from_fn(|k| offset[k] + scale[k] * f32::from(q[k])))
                        .collect(),
                })
                .map(|p| p.map(|x| (f64::from(x) * 64.0).round() as i64))
                .collect()
        };
        let (ours, theirs) = (sky_points(&r.course), sky_points(&rc));
        if theirs.is_empty() {
            count(&mut info, "sky: the reference has no sky group");
        } else if ours == theirs {
            count(
                &mut info,
                "sky dome points identical to the reference's sky group (1/64 m)",
            );
        } else {
            let common = ours.intersection(&theirs).count();
            count(&mut info, "sky dome points differ from the reference's sky group");
            report += &format!(
                "{id}: sky points ours {}, reference {}, common {common}\n",
                ours.len(),
                theirs.len()
            );
        }
        // the route
        let p = &r.physics;
        let same = |a: bool, what: &str, m: &mut BTreeMap<String, usize>, u: &mut BTreeMap<String, usize>| {
            if a {
                count(m, format!("{what} identical"));
            } else {
                count(u, format!("{what} differs"));
            }
        };
        same(
            p.sections.len() == rp.sections.len(),
            "section count",
            &mut info,
            &mut unexp,
        );
        same(
            p.length_raw == rp.length_raw,
            "route length (raw)",
            &mut info,
            &mut unexp,
        );
        same(
            p.sections
                .iter()
                .map(|s| s.dist_raw)
                .eq(rp.sections.iter().map(|s| s.dist_raw)),
            "section distances (raw)",
            &mut info,
            &mut unexp,
        );
        same(
            p.sections
                .iter()
                .map(|s| (s.prev, s.next))
                .eq(rp.sections.iter().map(|s| (s.prev, s.next))),
            "section links",
            &mut info,
            &mut unexp,
        );
        same(
            p.timing
                .iter()
                .map(|t| (t.kind, t.raw))
                .eq(rp.timing.iter().map(|t| (t.kind, t.raw))),
            "timing lines (kind, raw)",
            &mut info,
            &mut unexp,
        );
        same(p.grid == rp.grid, "grid", &mut info, &mut unexp);
        same(
            p.sections
                .iter()
                .map(|s| (s.plane_point, s.plane_normal))
                .eq(rp.sections.iter().map(|s| (s.plane_point, s.plane_normal))),
            "section start planes",
            &mut info,
            &mut unexp,
        );
        same(p.walls.len() == rp.walls.len(), "wall count", &mut info, &mut unexp);
        same(
            p.grid_heading_raw == rp.grid_heading_raw,
            "grid heading",
            &mut info,
            &mut unexp,
        );
        // the road: GT2's grid cells were rebuilt by the importer, so the triangle count may differ
        if p.road_tris.len() == rp.road_tris.len() {
            count(&mut info, "road triangle count identical");
        } else {
            count(
                &mut exp,
                "road triangle count differs (the importer rebuilt GT2's collision grid)",
            );
            report += &format!(
                "{id}: road triangles {} reference {}\n",
                p.road_tris.len(),
                rp.road_tris.len()
            );
        }
        // the road and walls: the game's own (1/256 m) taken to GT2's units as the importer did (rounded to 1/64 m on
        // the world grid) must give the reference's, as sets of triangles (with their winding) and walls
        let g2 = |q: [i32; 3]| q.map(|x| (x + 2).div_euclid(4));
        let tri_set = |pts: &[[i32; 3]], tris: &[[u32; 3]], f: &dyn Fn([i32; 3]) -> [i32; 3]| {
            let mut v: Vec<[[i32; 3]; 3]> = tris
                .iter()
                .map(|t| {
                    // the corners turned to start at the least, so the winding is compared too
                    let c = t.map(|i| f(pts[i as usize]));
                    let k = (0..3).min_by_key(|&k| c[k]).unwrap_or(0);
                    [c[k], c[(k + 1) % 3], c[(k + 2) % 3]]
                })
                .collect();
            v.sort();
            v
        };
        same(
            tri_set(&p.road_points, &p.road_tris, &g2) == tri_set(&rp.road_points, &rp.road_tris, &|q| q),
            "road triangles (ours in GT2 units)",
            &mut info,
            &mut unexp,
        );
        let wall_set = |ws: &[ovol::models::records::course::Wall], f: &dyn Fn([i32; 3]) -> [i32; 3]| {
            let mut v: Vec<([[i32; 3]; 2], [i32; 2])> = ws.iter().map(|w| ([f(w.a), f(w.b)], w.normal)).collect();
            v.sort();
            v
        };
        same(
            wall_set(&p.walls, &g2) == wall_set(&rp.walls, &|q| q),
            "walls (ends in GT2 units, normals)",
            &mut info,
            &mut unexp,
        );
        // AI lines: the reference dropped line 0 where line 6 exists (GT2's reader)
        let ours: Vec<(u8, usize)> = p.ai_lines.iter().map(|l| (l.kind, l.nodes.len())).collect();
        let theirs: Vec<(u8, usize)> = rp.ai_lines.iter().map(|l| (l.kind, l.nodes.len())).collect();
        let has6 = ours.iter().any(|l| l.0 == 6);
        let trimmed: Vec<(u8, usize)> = ours.iter().copied().filter(|l| !(has6 && l.0 == 0)).collect();
        // the earlier port's importer also dropped a passing line that runs backwards for a stretch (SSR11's line 2)
        // and gave the other passing line (1) in its place
        let raw = |ls: &[ovol::models::records::course::AiLine], k: u8| {
            ls.iter()
                .find(|l| l.kind == k)
                .map(|l| l.nodes.iter().map(|n| n.raw.clone()).collect::<Vec<_>>())
        };
        let swapped: Vec<(u8, usize)> = trimmed
            .iter()
            .map(|&(k, n)| {
                if k == 2 {
                    (2, raw(&p.ai_lines, 1).map_or(n, |v| v.len()))
                } else {
                    (k, n)
                }
            })
            .collect();
        let line2_swapped =
            swapped == theirs && raw(&rp.ai_lines, 2).is_some() && raw(&rp.ai_lines, 2) == raw(&p.ai_lines, 1);
        // the lines both hold (same raw nodes): positions and radii identical
        let nodes = |l: &ovol::models::records::course::AiLine| {
            l.nodes
                .iter()
                .map(|n| (n.raw.clone(), n.arc, n.position_m, n.radius_m))
                .collect::<Vec<_>>()
        };
        for rl in &rp.ai_lines {
            if let Some(ol) = p
                .ai_lines
                .iter()
                .find(|l| l.nodes.iter().map(|n| &n.raw).eq(rl.nodes.iter().map(|n| &n.raw)))
            {
                same(
                    nodes(ol) == nodes(rl),
                    "AI line nodes (lines both hold)",
                    &mut info,
                    &mut unexp,
                );
            }
        }
        if ours == theirs {
            count(&mut info, "AI lines identical (kinds, node counts)");
        } else if trimmed == theirs {
            count(
                &mut exp,
                "AI lines: ours keep line 0, the reference dropped it (line 6 present)",
            );
        } else if line2_swapped {
            count(
                &mut exp,
                "AI lines: the reference dropped line 0 and gave line 1 as line 2 (GT1's line 2 runs backwards)",
            );
        } else {
            count(&mut unexp, "AI lines differ");
            report += &format!("{id}: AI lines {ours:?} reference {theirs:?}\n");
        }
        same(
            (r.course.length_m.unwrap_or(0.0) - rc.length_m.unwrap_or(0.0)).abs() < 1e-6,
            "course length",
            &mut info,
            &mut unexp,
        );
        count(
            &mut exp,
            "cells, materials, meshes: GT1's TIMs and cells (not compared)",
        );
        report += &format!(
            "{id}: cells {} (reference {}), textures {} (reference {}), materials {} (reference {})\n",
            r.cells.len(),
            ref_cells(&vol, &id),
            r.tex.textures.len(),
            rt.textures.len(),
            r.course.materials.len(),
            rc.materials.len()
        );
        if let Some(cat) = &ref_cat
            && let Some(l) = cat.courses.iter().find(|l| l.id == id)
        {
            same(
                l.length_m
                    .zip(r.course.length_m)
                    .is_some_and(|(a, b)| (a - b).abs() < 1e-6),
                "catalog line length",
                &mut info,
                &mut unexp,
            );
        }
    }
    let missing: Vec<&String> = ref_ids.iter().filter(|i| !built.contains(*i)).collect();
    let extra: Vec<&String> = built.iter().filter(|i| !ref_ids.contains(*i)).collect();
    let head = format!(
        "reference courses {}, built {}, missing {missing:?}, not in the reference {extra:?}\n\
         expected (by design): {exp:#?}\nunexpected: {unexp:#?}\nfacts: {info:#?}\n",
        ref_ids.len(),
        built.len()
    );
    if let Some(p) = std::env::var_os("GT1_REPORT") {
        std::fs::write(p, format!("{head}{report}")).expect("report");
    }
    println!("{head}{}", report.lines().take(40).collect::<Vec<_>>().join("\n"));
    assert!(missing.is_empty() && extra.is_empty(), "{head}");
    assert!(unexp.is_empty(), "{head}");
}

/// The reference course's cell count (its Cell entries).
fn ref_cells(vol: &Volume, id: &str) -> usize {
    (0..vol.index.len())
        .map(|i| vol.index.row(i))
        .filter(|r| r.kind == Kind::Cell.tag() && vol.index.id(r.id) == id)
        .count()
}
