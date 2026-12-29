//! Every car and course of the installed titles converted for drawing on the software adapter (run with
//! `--ignored`; reads the installs only). A conversion error fails the test; the converter's notes are summed per
//! title and printed. One car and one course per title are also drawn and checked to cover part of the picture.
//! A car drawn by a title program (GT4) whose alpha rule differs from the shared fields on any range fails.
//!
//! Installs: `GT1_INSTALLED`, `GT2_INSTALLED`, `GT3_INSTALLED`, `GT4_INSTALLED` (defaults under
//! `~/.cache/gt-legacy/`, as the title crates' tests); a title whose folder is missing is skipped. `S0C_ONLY=gt2`
//! keeps one title.

use std::collections::BTreeMap;
use std::path::PathBuf;

use engine_render::{Camera, Frame, Layer, Light, RenderError, Renderer, WgpuRenderer};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::catalog::{CATALOG_ID, Catalog};
use draw::{
    CarBraking, CarOptions, CarReflection, CourseOptions, Decorator, DrawError, Drawable, DrawableCar, DrawableCourse,
    Scene,
};

fn root(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".cache/gt-legacy")
            .join(default)
    })
}

/// Every item belongs to exactly one of `owners` (each a list of item indices).
fn each_item_once<'a>(id: &str, n: usize, owners: impl Iterator<Item = &'a usize>) -> Result<(), DrawError> {
    let mut seen = vec![false; n];
    for &k in owners {
        match seen.get_mut(k) {
            Some(s) if !*s => *s = true,
            _ => {
                return Err(DrawError::Invalid(format!(
                    "{id}: item {k} past the items or listed twice"
                )));
            }
        }
    }
    match seen.iter().position(|s| !s) {
        Some(k) => Err(DrawError::Invalid(format!("{id}: item {k} in no part, group or cell"))),
        None => Ok(()),
    }
}

/// Every pass and every state variant is over an item of the drawable, at most one variant per item and state.
fn passes_and_variants_in_range(id: &str, l: &Drawable) -> Result<(), DrawError> {
    if l.passes.iter().any(|p| p.item >= l.items.len()) {
        return Err(DrawError::Invalid(format!("{id}: a pass over an item past the items")));
    }
    let mut seen = std::collections::BTreeSet::new();
    for v in &l.variants {
        if v.item >= l.items.len() || !seen.insert((v.item, format!("{:?}", v.state))) {
            return Err(DrawError::Invalid(format!(
                "{id}: a variant past the items or twice for one item"
            )));
        }
    }
    Ok(())
}

/// The car contract: every item is one part's, every wheel's parts exist, the level drawn is a level (or 0).
fn car_holds_together(c: DrawableCar) -> Result<Drawable, DrawError> {
    let id = "car";
    each_item_once(id, c.base.items.len(), c.parts.iter().filter_map(|p| p.item.as_ref()))?;
    passes_and_variants_in_range(id, &c.base)?;
    if c.base.follow_camera.iter().any(|&k| k >= c.base.items.len()) {
        return Err(DrawError::Invalid("car: a camera-following item past the items".into()));
    }
    if !c.night
        && c.wheels
            .iter()
            .flat_map(|w| &w.parts)
            .any(|&p| p as usize >= c.parts.len())
    {
        return Err(DrawError::Invalid("car: a wheel part past the parts".into()));
    }
    if !c.levels.is_empty() && c.level as usize >= c.levels.len() {
        return Err(DrawError::Invalid("car: the level drawn past the levels".into()));
    }
    Ok(c.base)
}

/// The course contract: every item is one resident group's or one cell's; the backdrop items are resident.
fn course_holds_together(c: DrawableCourse) -> Result<Drawable, DrawError> {
    let id = "course";
    each_item_once(
        id,
        c.base.items.len(),
        c.resident
            .iter()
            .flat_map(|g| &g.items)
            .chain(c.cells.iter().flat_map(|g| &g.items)),
    )?;
    passes_and_variants_in_range(id, &c.base)?;
    if c.base
        .follow_camera
        .iter()
        .any(|k| !c.resident.iter().any(|g| g.items.contains(k)))
    {
        return Err(DrawError::Invalid(
            "course: a backdrop item not in a resident group".into(),
        ));
    }
    Ok(c.base)
}

/// Draws `l` (under `decorators`) from its bounds and gives the share of pixels not the clear color.
fn covered(r: &mut WgpuRenderer, l: &Drawable, decorators: &[&dyn Decorator]) -> f64 {
    let (lo, hi) = l.bounds.expect("bounds");
    let c: [f32; 3] = std::array::from_fn(|a| 0.5 * (lo[a] + hi[a]));
    let rad = (0..3).map(|a| (hi[a] - lo[a]).powi(2)).sum::<f32>().sqrt() * 0.5;
    let cam = Camera {
        eye: [c[0] + rad * 1.2, c[1] + rad * 1.2, c[2] + rad * 1.2],
        target: c,
        up: [0.0, 1.0, 0.0],
        fov_y: 0.8,
        near: 0.05,
        center: [0.0, 0.0],
        x_scale: 1.0,
    };
    // the camera-following items (sky domes) and only they draw in the sky layer
    for (k, i) in l.items.iter().enumerate() {
        assert_eq!(
            i.layer == Layer::Sky,
            l.follow_camera.contains(&k),
            "item {k}: layer {:?}",
            i.layer
        );
    }
    let scene = Scene::decorated(l, cam, decorators);
    let items: Vec<_> = scene
        .items()
        .iter()
        .enumerate()
        .filter(|(k, _)| !l.follow_camera.contains(k))
        .map(|(_, i)| *i)
        .collect();
    let t = r.create_target(160, 100).expect("target");
    r.render(
        t,
        &Frame {
            camera: cam,
            light: Light::default(),
            exposure: l.frame.exposure.unwrap_or(1.0),
            clear: [0.0, 0.0, 1.0, 1.0],
            items: &items,
            env: None,
        },
    )
    .expect("render");
    let px = r.read_rgba(t).expect("read back");
    let n = px
        .chunks_exact(4)
        .filter(|p| !(p[0] == 0 && p[1] == 0 && p[2] == 255))
        .count();
    n as f64 / (160.0 * 100.0)
}

#[test]
#[ignore]
fn every_installed_car_and_course_converts() {
    // A device per title and per check: lavapipe's address space grows over thousands of resources (a 9 GB
    // `ulimit -v` ran out after a whole title), and dropping the device gives it back.
    // The software adapter on its own API unless GTL_RENDER_ADAPTER names another (GpuOptions::for_checks: with
    // every API listed, WSL's dzn and d3d12 GL drivers crashed the process under the ulimit).
    let opts = draw::gpu::for_checks().expect("GTL_RENDER_* settings");
    let software = || WgpuRenderer::new(&opts);
    if let Err(RenderError::NoAdapter(e)) = software() {
        eprintln!("skipped: no software adapter ({e})");
        return;
    }
    let only = std::env::var("S0C_ONLY").ok();
    let titles = [
        ("gt1", root("GT1_INSTALLED", "ovol/gt1"), "gt1-car-176", "gt1-mountain"),
        ("gt2", root("GT2_INSTALLED", "ovol/gt2"), "gt2-a222n", "gt2-mountain"),
        ("gt3", root("GT3_INSTALLED", "ovol/gt3"), "gt3-ni0026", "gt3-trialmt"),
        (
            "gt4",
            root("GT4_INSTALLED", "ovol/gt4"),
            "gt4-niss0007",
            "gt4-r-trialmt",
        ),
    ];
    let mut failures = Vec::new();
    for (title, dir, car, course) in titles {
        if only.as_deref().is_some_and(|o| o != title) {
            continue;
        }
        if !dir.is_dir() {
            eprintln!("{title}: {} missing, skipped", dir.display());
            continue;
        }
        let o = Ovol::open(&dir).expect("OVol");
        let key = Key {
            id: CATALOG_ID.into(),
            kind: Kind::Catalog.tag(),
            sub: 0,
        };
        let mut cars = Vec::new();
        let mut courses = Vec::new();
        for (_, cat) in o.read_each::<Catalog>(&key) {
            let cat = cat.expect("catalog");
            cars.extend(cat.cars.into_iter().map(|c| c.id));
            courses.extend(cat.courses.into_iter().map(|c| c.id));
        }
        // the drawing checks first, while the process is small
        for (what, id) in [("car", car), ("course", course)] {
            let mut r = software().expect("software adapter");
            let l = if what == "car" {
                draw::load_car(&mut r, &o, id, &CarOptions::default()).map(|c| c.base)
            } else {
                draw::load_course(&mut r, &o, id, &CourseOptions::default()).map(|c| c.base)
            }
            .expect("load");
            let share = covered(&mut r, &l, &[]);
            eprintln!("{title}: {what} {id} covers {:.0}% of the picture", share * 100.0);
            assert!(share > 0.05, "{id} draws almost nothing ({share})");
            if what == "car" {
                // the car under its state and pass decorators (braking variant, reflection passes; on GT2 also the
                // map a dusk course gives its cars, through a material override)
                let mut ds: Vec<Box<dyn Decorator>> = vec![Box::new(CarBraking), Box::new(CarReflection::own())];
                if title == "gt2" {
                    ds.push(Box::new(
                        CarReflection::from_course(&mut r, &o, &l, "gt2-sprint2").expect("GT2 dusk map"),
                    ));
                }
                let refs: Vec<&dyn Decorator> = ds.iter().map(|d| d.as_ref()).collect();
                let decorated = covered(&mut r, &l, &refs);
                eprintln!(
                    "{title}: car {id} decorated covers {:.0}%; {} passes, {} variants",
                    decorated * 100.0,
                    l.passes.len(),
                    l.variants.len()
                );
                assert!(
                    decorated >= share * 0.99,
                    "{id}: decorated draws less ({decorated} < {share})"
                );
            }
        }
        let (mut passes, mut variants, mut with_passes, mut with_variants) = (0u64, 0u64, 0u64, 0u64);
        let mut r = software().expect("software adapter");
        let mut notes: BTreeMap<String, u64> = BTreeMap::new();
        let mut empty = Vec::new();
        let (mut tris, mut items) = (0u64, 0u64);
        for id in &cars {
            r.clear_resources();
            match draw::load_car(&mut r, &o, id, &CarOptions::default()).and_then(car_holds_together) {
                Ok(l) => {
                    if l.items.is_empty() {
                        empty.push(id.clone());
                    }
                    tris += l.triangles;
                    items += l.items.len() as u64;
                    passes += l.passes.len() as u64;
                    variants += l.variants.len() as u64;
                    with_passes += u64::from(!l.passes.is_empty());
                    with_variants += u64::from(!l.variants.is_empty());
                    for (k, n) in l.report.notes {
                        *notes.entry(format!("car: {k}")).or_default() += n;
                    }
                }
                Err(e) => failures.push(format!("{id}: {e}")),
            }
        }
        for id in &courses {
            r.clear_resources();
            match draw::load_course(&mut r, &o, id, &CourseOptions::default()).and_then(course_holds_together) {
                Ok(l) => {
                    if l.items.is_empty() {
                        empty.push(id.clone());
                    }
                    tris += l.triangles;
                    items += l.items.len() as u64;
                    for (k, n) in l.report.notes {
                        *notes.entry(format!("course: {k}")).or_default() += n;
                    }
                }
                Err(e) => failures.push(format!("{id}: {e}")),
            }
        }
        eprintln!(
            "{title}: {} cars, {} courses, {items} items, {tris} triangles; drawing nothing: {} {:?}",
            cars.len(),
            courses.len(),
            empty.len(),
            empty.iter().take(12).collect::<Vec<_>>()
        );
        eprintln!(
            "{title}: cars with reflection passes {with_passes} ({passes} passes), with a braking variant \
             {with_variants} ({variants} items)"
        );
        for (k, n) in &notes {
            eprintln!("  {n:>9}  {k}");
            // A title program reproduces the shared fields' picture first; a range where its alpha rule
            // differs is a failure
            if k.contains("the program's rule differs") {
                failures.push(format!("{title}: {n} x {k}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} conversions failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
