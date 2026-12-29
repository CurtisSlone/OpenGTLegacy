//! The census of GT4's drawing facts (`Car.draw`) against the program walker (run with `--ignored`; needs
//! the player's disc, read only):
//!
//! * `GT4_DISC`: the disc image (the NTSC-U image);
//! * `GT4_CARS`: only these car codes (comma separated).
//!
//! For every car the install would write (drawn on the rows the install uses: a car file with a `data_from` link on
//! the linked car's axles):
//!
//! 1. **Each run is what the walker drew.** Every range run of every part (the shared sets and their `extra` sets,
//!    day and night) is walked again from the record alone: the part's source slot, the run's model, the part's LOD
//!    (0 for parts with none), the switch cases of the set, the part and the range's material. The batch at the run's
//!    (draw, batch) must exist, and its GS state as the walker saw it (PRIM, ALPHA, FIX, the alpha test, FBMSK, the
//!    depth mask, TEX0 TCC / TFX, the vertex streams) must equal the run's state. The runs of one batch in one part
//!    add up to the batch's triangles.
//! 2. **Every batch the walker draws is in the record.** The body's models 0 and 1 at LODs 0..2, with the brake and
//!    lamp switches each at case 0 and 1, its model 2 at LOD 0, the wheel set's models, both tire sets, and each
//!    wheel's VM block walk: every batch with triangles must be the batch of some run (the same draw, compared as the
//!    walker gives it, and the same batch in it). A car drawn without wheels (no axles) has no wheel, tire or VM
//!    block walks, and its VM blocks' origin draws are not drawn (as before): those batches are counted apart.
//!
//! The test prints the totals and every car or batch that fails.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use ovol::insert::Field;
use title_disc::image::Image;
use ovol::models::records::car::MeshSet;
use ovol::models::records::draw::{DrawFacts, GsVertex, NativeState, SetFacts, SwitchCase};
use title_gt4::data;
use title_gt4::draw::car;
use title_gt4::draw::mdls::Set;
use title_gt4::draw::view::{self, VAR_BRAKE, VAR_LAMPS, VM_VARS};
use title_gt4::draw::walk::{self, Batch, Draw, Picks};
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

/// A car's model sets by CAR4 slot (2 body, 4 wheels, 7 / 8 tires).
struct Sets(BTreeMap<u8, Set>);

impl Sets {
    fn of(car4: &[u8]) -> Sets {
        let secs = view::car4(car4).expect("CAR4 sections");
        let mut m = BTreeMap::new();
        for slot in [2u8, 4, 7, 8] {
            let Some(b) = secs
                .iter()
                .find(|s| s.0 == usize::from(slot) && &s.3 == b"MDLS")
                .and_then(|s| car4.get(s.1..s.1 + s.2))
            else {
                continue;
            };
            let set = if slot == 2 {
                Set::car_body(b.to_vec())
            } else {
                Set::new(b.to_vec())
            }
            .expect("model set");
            m.insert(slot, set);
        }
        Sets(m)
    }
}

/// One walk: the slot, model, LOD and switch picks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct WalkKey {
    slot: u8,
    model: u8,
    lod: u8,
    picks: Vec<(u16, u8)>,
}

/// A walk's draws with each draw's batches (with their texture set: the wheel face reads set 3, as the build does).
type Walked = Vec<(Draw, Vec<(Batch, Option<usize>)>)>;

fn walk_of(sets: &Sets, k: &WalkKey, cache: &mut HashMap<WalkKey, Walked>) -> Option<Walked> {
    if let Some(w) = cache.get(k) {
        return Some(w.clone());
    }
    let set = sets.0.get(&k.slot)?;
    if usize::from(k.model) >= usize::from(set.m.models) {
        return None;
    }
    let picks: Picks = k.picks.iter().copied().collect();
    let (draws, _) = walk::model_draws(set, usize::from(k.model), k.lod, &picks).ok()?;
    let mut out = Vec::new();
    for d in draws {
        let mut bs = walk::draw_batches(set, std::slice::from_ref(&d)).ok()?;
        if k.slot == 4 {
            for (b, s) in &mut bs {
                if b.tex & 0x200 != 0 && set.tex.len() > 3 {
                    *s = Some(3);
                }
            }
        }
        out.push((d, bs));
    }
    cache.insert(k.clone(), out.clone());
    Some(out)
}

/// The record's state equals what the walker saw of the batch; the first field that differs otherwise.
fn state_differs(st: &NativeState, b: &Batch, set: &Set, s: Option<usize>) -> Option<&'static str> {
    let NativeState::Gs(g) = st else {
        return Some("not a GS state");
    };
    let tex = s.and_then(|s| b.texture().and_then(|t| set.tex.get(s)?.entries.get(t).copied()));
    let (n, c) = (
        b.verts.iter().any(|v| v.n.is_some()),
        b.verts.iter().any(|v| v.c.is_some()),
    );
    let vertex = match (n, c) {
        (false, false) => GsVertex::Plain,
        (true, false) => GsVertex::Normals,
        (false, true) => GsVertex::Colors,
        (true, true) => GsVertex::Both,
    };
    let checks: [(&'static str, bool); 12] = [
        ("prim", g.prim == b.prim),
        ("alpha", g.alpha == b.gs.alpha),
        ("fix", g.fix == b.gs.fix),
        ("ate", g.test.ate == b.gs.ate),
        ("atst", g.test.atst == b.gs.atst.0),
        ("aref", g.test.aref == b.gs.atst.1),
        ("afail", g.test.afail == b.gs.atest),
        ("fbmsk", g.fbmsk == b.gs.fbmask),
        ("zmsk", g.zmsk != b.gs.zwrite),
        ("tcc", g.tex.map(|t| t.tcc) == tex.map(|e| (e >> 34) & 1 != 0)),
        ("tfx", g.tex.map(|t| t.tfx) == tex.map(|e| ((e >> 35) & 3) as u8)),
        ("vertex", g.vertex == vertex),
    ];
    checks.iter().find(|c| !c.1).map(|c| c.0)
}

#[derive(Default)]
struct Totals {
    cars: usize,
    not_built: usize,
    runs: usize,
    run_triangles: u64,
    states: usize,
    part_batches: usize,
    walker_batches: usize,
    walker_triangles: u64,
    covered: usize,
    wheelless: usize,
    vm_origin_undrawn: usize,
    failures: Vec<String>,
}

/// A batch's runs in one part: (model, draw, batch, picks, texel part).
type SumKey = (u8, u32, u16, Vec<(u16, u8)>, u8);

/// Part 1 over one set (shared or extra): each run walked again from the record.
#[allow(clippy::too_many_arguments)]
fn check_runs(
    t: &mut Totals,
    code: &str,
    name: &str,
    sets: &Sets,
    d: &DrawFacts,
    s: &MeshSet,
    f: &SetFacts,
    extra: bool,
    cache: &mut HashMap<WalkKey, Walked>,
    seen: &mut HashSet<(u8, String, u16)>,
) {
    let (mset, materials, parts, meshes) = if extra {
        (&f.extra, &f.extra_materials, &f.extra_parts, &f.extra_meshes)
    } else {
        (s, &f.materials, &f.parts, &f.meshes)
    };
    for (pi, (inst, pf)) in mset.parts.iter().zip(parts).enumerate() {
        let Some(slot) = pf.source else {
            t.failures
                .push(format!("{code} {name} part {pi} ({}): no source slot", inst.name));
            continue;
        };
        let (Some(mesh), Some(mf)) = (mset.meshes.get(inst.mesh as usize), meshes.get(inst.mesh as usize)) else {
            t.failures
                .push(format!("{code} {name} part {pi}: no mesh {}", inst.mesh));
            continue;
        };
        // (model, draw, batch, picks, texel part) -> (triangles in runs, the batch's triangles): a batch split by
        // its alpha test is drawn twice, its passing and its failing texels, each pass with all its triangles
        let mut sums: BTreeMap<SumKey, (u64, u64)> = BTreeMap::new();
        for (r, rf) in mesh.ranges.iter().zip(&mf.ranges) {
            let when = materials.get(r.material as usize).and_then(|m| m.when);
            let mut picks: BTreeMap<u16, u8> = BTreeMap::new();
            for c in f.cases.iter().chain(&pf.cases).chain(when.as_ref()) {
                picks.insert(c.var, c.case);
            }
            let picks: Vec<(u16, u8)> = picks.into_iter().collect();
            for run in &rf.runs {
                t.runs += 1;
                t.run_triangles += u64::from(run.triangles);
                let k = WalkKey {
                    slot,
                    model: run.model,
                    lod: inst.lod.unwrap_or(0),
                    picks: picks.clone(),
                };
                let Some(w) = walk_of(sets, &k, cache) else {
                    t.failures.push(format!("{code} {name} part {pi}: no walk {k:?}"));
                    continue;
                };
                let Some((draw, bs)) = w.get(run.draw as usize) else {
                    t.failures
                        .push(format!("{code} {name} part {pi}: no draw {} in {k:?}", run.draw));
                    continue;
                };
                let Some((b, ts)) = bs.get(usize::from(run.batch)) else {
                    t.failures.push(format!(
                        "{code} {name} part {pi}: no batch {} of draw {}",
                        run.batch, run.draw
                    ));
                    continue;
                };
                let Some(st) = d.states.get(run.state as usize) else {
                    t.failures
                        .push(format!("{code} {name} part {pi}: state {} past the table", run.state));
                    continue;
                };
                if let Some(what) = state_differs(st, b, &sets.0[&slot], *ts) {
                    t.failures.push(format!(
                        "{code} {name} part {pi} ({}): draw {} batch {}: {what} differs",
                        inst.name, run.draw, run.batch
                    ));
                }
                seen.insert((slot, format!("{draw:?}"), run.batch));
                let e = sums
                    .entry((run.model, run.draw, run.batch, picks.clone(), run.texels as u8))
                    .or_default();
                e.0 += u64::from(run.triangles);
                e.1 = b.tris.len() as u64;
            }
        }
        for ((model, draw, batch, _, _), (have, want)) in sums {
            t.part_batches += 1;
            if have != want {
                t.failures.push(format!(
                    "{code} {name} part {pi} ({}): model {model} draw {draw} batch {batch}: {have} triangles in runs \
                     for {want}",
                    inst.name
                ));
            }
        }
    }
}

/// Part 2: every batch the walker draws for the car, as (slot, draw, batch).
/// A car drawn without wheels (no axles: a car file with no SpecDB row and no link) leaves out the wheel, tire and
/// VM block walks; its VM blocks' origin draws are not drawn at all (as before), and are listed apart.
fn walker_batches(
    sets: &Sets,
    wheels: bool,
    cache: &mut HashMap<WalkKey, Walked>,
) -> Vec<(u8, String, u16, u64, String, bool)> {
    let mut keys = Vec::new();
    if let Some(body) = sets.0.get(&2) {
        for lamps in [0u8, 1] {
            for brake in [0u8, 1] {
                for model in [0u8, 1] {
                    for lod in 0..3u8 {
                        keys.push(WalkKey {
                            slot: 2,
                            model,
                            lod,
                            picks: vec![(VAR_BRAKE, brake), (VAR_LAMPS, lamps)],
                        });
                    }
                }
            }
            keys.push(WalkKey {
                slot: 2,
                model: 2,
                lod: 0,
                picks: vec![(VAR_LAMPS, lamps)],
            });
        }
        if wheels && body.m.models > 0 {
            for k in 0..VM_VARS.len() {
                keys.push(WalkKey {
                    slot: 2,
                    model: 0,
                    lod: 0,
                    picks: view::vm_cases(k).iter().map(|c: &SwitchCase| (c.var, c.case)).collect(),
                });
            }
        }
    }
    if wheels && sets.0.contains_key(&7) && sets.0.contains_key(&8) {
        if let Some(w) = sets.0.get(&4) {
            for model in 0..w.m.models.min(4) {
                keys.push(WalkKey {
                    slot: 4,
                    model: model as u8,
                    lod: 0,
                    picks: Vec::new(),
                });
            }
        }
        for slot in [7u8, 8] {
            keys.push(WalkKey {
                slot,
                model: 0,
                lod: 0,
                picks: Vec::new(),
            });
        }
    }
    let mut out = Vec::new();
    let mut done = HashSet::new();
    for k in keys {
        let Some(w) = walk_of(sets, &k, cache) else { continue };
        let origin = match sets.0.get(&2) {
            Some(body) if !wheels && k.slot == 2 && k.model < 2 => {
                let picks: Picks = k.picks.iter().copied().collect();
                view::vm_origin_draws(body, usize::from(k.model), k.lod, &picks).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        for (di, (d, bs)) in w.iter().enumerate() {
            for (i, (b, _)) in bs.iter().enumerate() {
                if b.tris.is_empty() {
                    continue;
                }
                let key = (k.slot, format!("{d:?}"), i as u16);
                if done.insert(key.clone()) {
                    out.push((
                        key.0,
                        key.1,
                        key.2,
                        b.tris.len() as u64,
                        format!("{k:?} draw {di}"),
                        origin.contains(d),
                    ));
                }
            }
        }
    }
    out
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn draw_facts_hold_every_walked_batch() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt4 = Gt4Disc::open(&img).expect("GT4 volumes");
    let sdb = data::Specdb::open(&gt4).expect("SpecDB");
    let only: Option<Vec<String>> = std::env::var("GT4_CARS")
        .ok()
        .map(|s| s.split(',').map(|x| x.trim().to_string()).collect());
    let decided = assets::repository_decided().expect("the game volume");
    let ins = title_gt4::install::inserts(&decided).expect("GT4's facts");
    let codes = data::car_codes(&gt4);
    let code_of: BTreeMap<String, String> = codes.iter().map(|c| (data::car_id(c), c.clone())).collect();
    let mut t = Totals::default();
    for code in codes {
        if only.as_ref().is_some_and(|o| !o.contains(&code)) {
            continue;
        }
        // the rows the install draws the car with: a car file with a `data_from` link stands on the linked car's
        // axles (`install::install`)
        let mut rows = sdb.draw_rows(&code);
        if let Some(from) = ins
            .get(&data::car_id(&code), Field::DataFrom)
            .and_then(|e| code_of.get(&e.value))
        {
            let l = sdb.draw_rows(from);
            rows.axles = l.axles;
            rows.ride = l.ride;
        }
        let built = match car::from_disc_with(&gt4, &code, &rows) {
            Ok(b) => b,
            Err(_) => {
                t.not_built += 1;
                continue;
            }
        };
        t.cars += 1;
        let car4 = gt4.contents(&format!("{}{code}", data::CAR_LOD)).expect("car file");
        let sets = Sets::of(&car4);
        let d = &built.draw;
        t.states += d.states.len();
        let mut cache = HashMap::new();
        let mut seen = HashSet::new();
        let v = &built.visual;
        for extra in [false, true] {
            let x = if extra { " extra" } else { "" };
            check_runs(
                &mut t,
                &code,
                &format!("body{x}"),
                &sets,
                d,
                &v.body,
                &d.body,
                extra,
                &mut cache,
                &mut seen,
            );
            if let (Some(s), Some(f)) = (&v.night, &d.night) {
                check_runs(
                    &mut t,
                    &code,
                    &format!("night{x}"),
                    &sets,
                    d,
                    s,
                    f,
                    extra,
                    &mut cache,
                    &mut seen,
                );
            }
        }
        let wheels = !v.wheels.is_empty();
        if !wheels {
            t.wheelless += 1;
        }
        for (slot, draw, batch, tris, walk, vm_origin) in walker_batches(&sets, wheels, &mut cache) {
            if vm_origin && !seen.contains(&(slot, draw.clone(), batch)) {
                t.vm_origin_undrawn += 1;
                continue;
            }
            t.walker_batches += 1;
            t.walker_triangles += tris;
            if seen.contains(&(slot, draw.clone(), batch)) {
                t.covered += 1;
            } else {
                t.failures
                    .push(format!("{code}: {walk}: batch {batch} of {draw} not in the record"));
            }
        }
    }
    let show: usize = std::env::var("GT4_SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    for f in t.failures.iter().take(show) {
        println!("FAIL\t{f}");
    }
    println!(
        "cars {} (not built {}), states {} (summed per car), runs {} ({} triangles), part batches {}, walker batches {} \
         ({} triangles), in the record {}, cars drawn without wheels {} (their VM origin batches, not drawn: {}), failures {}",
        t.cars,
        t.not_built,
        t.states,
        t.runs,
        t.run_triangles,
        t.part_batches,
        t.walker_batches,
        t.walker_triangles,
        t.covered,
        t.wheelless,
        t.vm_origin_undrawn,
        t.failures.len()
    );
    assert!(t.cars > 0, "no cars");
    assert!(t.failures.is_empty(), "{} failures", t.failures.len());
}

/// The install that writes `Car.draw` leaves every other field as it was. `GT4_BEFORE` and `GT4_INSTALLED` are
/// two OVol roots (each holding `gt4/`) written from the same disc before and after the change: every car record
/// encodes to the same bytes with `draw` cleared, and every car's texture set starts with the old one's textures
/// unchanged (the drawing facts' left-out passes add theirs after them); an `Origin` differs only in its build
/// steps' versions and its parts' hashes. Every other entry has the same SHA-256.
#[test]
#[ignore = "needs two GT4 installs"]
fn shared_fields_unchanged() {
    use ovol::compression::unpack;
    use ovol::format::codec::{decode_blocks, encode_blocks};
    use ovol::io::read::Volume;
    use ovol::models::container::kind::Kind;
    use ovol::models::records::car::Car;
    use ovol::models::records::origin::Origin;
    use ovol::models::records::texture::TexSet;
    let vol = |var: &str| {
        let p = PathBuf::from(std::env::var_os(var).unwrap_or_else(|| panic!("{var}")));
        Volume::open(&p.join("gt4")).expect("volume")
    };
    let (old, new) = (vol("GT4_BEFORE"), vol("GT4_INSTALLED"));
    let rows = |v: &Volume| {
        let mut m = BTreeMap::new();
        for i in 0..v.index.len() {
            let r = v.index.row(i);
            m.insert((v.index.id(r.id).to_string(), r.kind, r.sub), (i, r.sha_unpacked));
        }
        m
    };
    let (ro, rn) = (rows(&old), rows(&new));
    assert_eq!(
        ro.keys().collect::<Vec<_>>(),
        rn.keys().collect::<Vec<_>>(),
        "the entries differ"
    );
    let bytes = |v: &Volume, i: usize| {
        let r = v.index.row(i);
        unpack(&v.read_row(&r).expect("read").bytes).expect("unpack")
    };
    let (mut cars, mut texsets, mut same, mut added, mut with_draw) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut origins = 0usize;
    let mut bad = Vec::new();
    for (k, (io, so)) in &ro {
        let (inn, sn) = rn[k];
        if k.1 == Kind::Car.tag() {
            cars += 1;
            let a: Car = decode_blocks(&bytes(&old, *io), &k.0).expect("old car");
            let mut b: Car = decode_blocks(&bytes(&new, inn), &k.0).expect("new car");
            with_draw += usize::from(b.draw.is_some());
            b.draw = None;
            if encode_blocks(&a).expect("encode") != encode_blocks(&b).expect("encode") {
                bad.push(format!("car {}: a shared field differs", k.0));
            }
        } else if k.1 == Kind::TexSet.tag() && *so != sn {
            texsets += 1;
            let a: TexSet = decode_blocks(&bytes(&old, *io), &k.0).expect("old texset");
            let b: TexSet = decode_blocks(&bytes(&new, inn), &k.0).expect("new texset");
            let n = a.textures.len();
            if b.textures.len() < n
                || encode_blocks(&TexSet {
                    textures: b.textures[..n].to_vec(),
                })
                .expect("encode")
                    != encode_blocks(&a).expect("encode")
            {
                bad.push(format!("texset {}: the old textures changed", k.0));
            }
            added += b.textures.len() - n.min(b.textures.len());
        } else if k.1 == Kind::Origin.tag() && *so != sn {
            // the build steps' versions (GT4 data version 5 -> 6) and the hashes of the parts the origin describes
            // (the car and its texture set) move; the rest stays
            origins += 1;
            let plain = |v: &Volume, i: usize| -> Vec<u8> {
                let mut o: Origin = decode_blocks(&bytes(v, i), &k.0).expect("origin");
                for s in &mut o.made_by {
                    s.tool.version = None;
                }
                for p in &mut o.parts {
                    p.sha = Default::default();
                }
                encode_blocks(&o).expect("encode")
            };
            if plain(&old, *io) != plain(&new, inn) {
                bad.push(format!("origin {}: more than its versions and part hashes differ", k.0));
            }
        } else if *so == sn {
            same += 1;
        } else {
            bad.push(format!("{k:?}: differs"));
        }
    }
    for b in bad.iter().take(20) {
        println!("FAIL\t{b}");
    }
    println!(
        "cars {cars} (with drawing facts {with_draw}), texture sets grown {texsets} (+{added} textures), origins with new \
         versions / part hashes {origins}, other entries the same {same}, failures {}",
        bad.len()
    );
    assert!(bad.is_empty());
}
