//! Tile pictures from installed title content: each tile lists candidates across titles (a car or
//! a course, any of GT1-GT4); the first whose record is installed in one of the OVol roots is drawn offscreen at
//! startup with the common renderer (the draw system), at one texel per art pixel of the chrome's grid, and kept as an
//! image. None installed: the tile has no picture (the base look). A drawn picture is kept in the player's cache
//! folder ([`engine_ui::cache_dir`], `menu-pictures/`) under what it was drawn from (the tile, the candidate, the
//! size, the car view, the holding OVol's [`Ovol::stamp`]); a later start takes it from there and draws only what
//! changed (a new install, another layout). Nothing has to be cleared by hand.

use std::collections::HashMap;
use std::path::PathBuf;

use camera::orbit;
use draw::{CourseOptions, Scene};
use engine_render::{Camera, Image, Renderer};
use ovol::io::Ovol;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::course::Physics;

use crate::art::MenuArt;
use crate::layout::{CarView, Layout, PictureKind, PictureSource};
use crate::turntable::{MenuCar, Turntable, drawn, orbit_camera};

/// The OVol roots that open (v2); a root that does not open is logged and skipped (an older OVol, a missing
/// folder).
pub fn open_roots(roots: &[PathBuf]) -> Vec<(PathBuf, std::sync::Arc<Ovol>)> {
    let mut out = Vec::new();
    for r in roots {
        match Ovol::shared(r) {
            Ok(o) => out.push((r.clone(), o)),
            Err(e) => crate::log(&format!("OVol root {}: {e}; skipped", r.display())),
        }
    }
    out
}

fn key(kind: Kind, id: &str) -> Key {
    Key {
        id: id.to_string(),
        kind: kind.tag(),
        sub: 0,
    }
}

/// The first car or course candidate whose record is installed, and the root holding it (art candidates are
/// skipped: [`draw_all`] takes them from the menu art).
pub fn pick<'a>(
    roots: &'a [(PathBuf, std::sync::Arc<Ovol>)],
    c: &'a [PictureSource],
) -> Option<(&'a PictureSource, &'a Ovol)> {
    c.iter().find_map(|s| {
        let k = match s.kind {
            PictureKind::Car => key(Kind::Car, &s.id),
            PictureKind::Course => key(Kind::Course, &s.id),
            PictureKind::Art => return None,
        };
        roots
            .iter()
            .find(|(_, o)| o.which(&k).is_some())
            .map(|(_, o)| (s, &**o))
    })
}

/// The first candidate that is installed: an art piece some installed title holds, or a car or course record.
enum Chosen<'a> {
    Art(String, engine_render::Image, crate::art::Fit),
    Render(&'a PictureSource, &'a Ovol),
}

fn choose<'a>(
    roots: &'a [(PathBuf, std::sync::Arc<Ovol>)],
    art: &MenuArt,
    c: &'a [PictureSource],
) -> Option<Chosen<'a>> {
    c.iter().find_map(|s| match s.kind {
        PictureKind::Art => art
            .picture(&s.id, &s.titles)
            .and_then(|(t, img)| match s.crop {
                Some([x, y, w, h]) => crate::art::crop(&img, x, y, w, h).map(|c| (t, c)),
                None => Some((t, img)),
            })
            .map(|(t, img)| Chosen::Art(t, img, s.fit)),
        _ => pick(roots, std::slice::from_ref(s)).map(|(s, o)| Chosen::Render(s, o)),
    })
}

/// Behind the pole slot, along the grid heading (`camera::orbit::grid`; the course's physics record: GT1 / GT2
/// grid slots, GT3 / GT4 start points). None: the course has neither.
fn grid_camera(o: &Ovol, id: &str) -> Option<Camera> {
    let p: Physics = o.read_record(&key(Kind::Physics, id))?.ok()?;
    let (pos, heading) = if let Some(g) = p.grid.first() {
        let u = p.grid_unit_m;
        let pos = [f64::from(g[0]) * u, f64::from(g[1]) * u, f64::from(g[2]) * u];
        // 4096 a turn, 0 along -z, 1024 along +x
        (pos, f64::from(p.grid_heading_raw) / 4096.0 * std::f64::consts::TAU)
    } else {
        let s = p.starts.first()?;
        (s.position_m, s.heading_rad)
    };
    Some(drawn(orbit::grid(pos.map(|x| x as f32), heading as f32)))
}

/// The picture of one candidate, `w` x `h` pixels. A car is drawn the menus' way (`turntable::MenuCar`: the
/// studio light, the reflection passes at the menu strength, GT2's floor disc) from its orbit view.
fn draw(r: &mut dyn Renderer, o: &Ovol, s: &PictureSource, (w, h): (u32, u32), v: &CarView) -> Result<Image, String> {
    let t = std::time::Instant::now();
    let view = s.view.as_deref();
    let scene = match s.kind {
        PictureKind::Car => {
            // the turntable's camera, held at the view's yaw
            let car = MenuCar::load(r, o, &s.id, 0, None, v)?;
            let name = view.unwrap_or("three-quarter");
            let yaw = v
                .views
                .get(name)
                .or_else(|| v.views.get("three-quarter"))
                .copied()
                .unwrap_or(140.0);
            let cam = orbit_camera(car.floor_point(), yaw.to_radians(), w as f32 / h.max(1) as f32, v);
            car.scene(cam)
        }
        PictureKind::Art => return Err("art is not drawn".into()),
        PictureKind::Course => {
            let c = draw::load_course(r, o, &s.id, &CourseOptions::default()).map_err(|e| e.to_string())?;
            let cam = match view.unwrap_or("grid") {
                "grid" => grid_camera(o, &s.id).unwrap_or_else(|| drawn(orbit::named(c.base.bounds, "low"))),
                v => drawn(orbit::named(c.base.bounds, v)),
            };
            Scene::of(&c.base, cam)
        }
    };
    let target = r.create_target(w, h).map_err(|e| e.to_string())?;
    r.render(target, &scene.frame()).map_err(|e| e.to_string())?;
    let rgba = r.read_rgba(target).map_err(|e| e.to_string())?;
    crate::log(&format!(
        "picture {} {}: {w} x {h}, {:.2} s",
        if s.kind == PictureKind::Car { "car" } else { "course" },
        s.id,
        t.elapsed().as_secs_f64()
    ));
    Ok(Image {
        width: w,
        height: h,
        rgba,
    })
}

/// A tile's picture size: one texel per art pixel.
fn tile_size(l: &Layout, rect: [f32; 4]) -> (u32, u32) {
    let g = l.pixel_grid.max(1.0);
    (
        ((rect[2] / g).round() as u32).max(1),
        ((rect[3] / g).round() as u32).max(1),
    )
}

/// The live turntables by tile id: each tile with `turntable` gets its first installed car, loaded once and kept
/// (its renderer resources stay: call after [`draw_all`], which clears them, and before nothing else clears them).
/// A car that fails to load is logged and its tile shows its box only.
pub fn turntables(
    r: &mut dyn Renderer,
    roots: &[(PathBuf, std::sync::Arc<Ovol>)],
    l: &Layout,
) -> HashMap<String, Turntable> {
    let mut out = HashMap::new();
    for t in l.pages.iter().flat_map(|p| &p.tiles).filter(|t| t.turntable) {
        let Some((s, o)) = pick(roots, &t.pictures) else {
            continue;
        };
        let t0 = std::time::Instant::now();
        let made = MenuCar::load(r, o, &s.id, 0, None, &l.car_view)
            .and_then(|car| Turntable::new(r, car, tile_size(l, t.rect), &l.car_view));
        match made {
            Ok(tt) => {
                crate::log(&format!(
                    "turntable for {}: car {}, {} x {} texels, {} items, {} triangles, loaded in {:.2} s",
                    t.id,
                    s.id,
                    tt.size.0,
                    tt.size.1,
                    tt.car.base.items.len(),
                    tt.car.base.triangles,
                    t0.elapsed().as_secs_f64()
                ));
                out.insert(t.id.clone(), tt);
            }
            Err(e) => crate::log(&format!("turntable for {}: {}: {e}", t.id, s.id)),
        }
    }
    out
}

/// Every tile's picture by tile id, drawn at one pixel per art pixel. Drops every renderer resource afterwards
/// (call before making the menu's own textures). A picture that fails is logged and left out.
pub fn draw_all(
    r: &mut dyn Renderer,
    roots: &[(PathBuf, std::sync::Arc<Ovol>)],
    art: &MenuArt,
    l: &Layout,
) -> HashMap<String, Image> {
    let mut out = HashMap::new();
    if roots.is_empty() {
        return out;
    }
    // turntable tiles are drawn live (`turntables`)
    for t in l.pages.iter().flat_map(|p| &p.tiles).filter(|t| !t.turntable) {
        let (s, o) = match choose(roots, art, &t.pictures) {
            None => continue,
            Some(Chosen::Art(title, img, fit)) => {
                let size = tile_size(l, t.rect);
                crate::log(&format!(
                    "picture for {}: {title} menu art, {} x {} into {} x {} ({:?})",
                    t.id,
                    img.width,
                    img.height,
                    size.0,
                    size.1,
                    fit.resolve((img.width, img.height), size)
                ));
                out.insert(t.id.clone(), crate::art::fit_into(&img, size, fit));
                continue;
            }
            Some(Chosen::Render(s, o)) => (s, o),
        };
        let size = tile_size(l, t.rect);
        let key = cache::key(&t.id, s, size, &l.car_view, o);
        if let Some(img) = cache::read(&key, size) {
            crate::log(&format!("picture for {}: {} from the cache", t.id, s.id));
            out.insert(t.id.clone(), img);
            continue;
        }
        match draw(r, o, s, size, &l.car_view) {
            Ok(img) => {
                cache::write(&key, &img);
                out.insert(t.id.clone(), img);
            }
            Err(e) => crate::log(&format!("picture for {}: {}: {e}", t.id, s.id)),
        }
        // models and textures of one item at a time
        r.clear_resources();
    }
    out
}

/// The drawn tile pictures kept between starts: one file a picture, named by a hash of what it was drawn from, the
/// whole key inside (checked on read: a hash collision is a miss). A file that is missing, damaged or of another
/// key is drawn again; a write that fails is logged and the picture used anyway.
mod cache {
    use super::{CarView, Image, Ovol, PictureSource};
    use std::path::PathBuf;

    /// Raised when the drawing changes (the draw system's conversion, the menus' car view code): old files are then
    /// misses and are drawn again.
    const VERSION: u32 = 1;
    const MAGIC: &[u8; 8] = b"GTLPIC1\n";

    fn dir() -> Option<PathBuf> {
        engine_ui::cache_dir(&crate::files::CACHE).map(|d| d.join("menu-pictures"))
    }

    fn fnv(b: &[u8]) -> u64 {
        b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| {
            (h ^ u64::from(*x)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// What the picture of tile `tile` is drawn from, as text.
    pub fn key(tile: &str, s: &PictureSource, size: (u32, u32), v: &CarView, o: &Ovol) -> String {
        format!(
            "version {VERSION} game {}\ntile {tile}\nsource {s:?}\nsize {} {}\ncar view {v:?}\nroot {}\nstamp {}\n",
            env!("CARGO_PKG_VERSION"),
            size.0,
            size.1,
            o.root.display(),
            Ovol::stamp(&o.root)
        )
    }

    fn path(key: &str) -> Option<PathBuf> {
        dir().map(|d| d.join(format!("{:016x}.pic", fnv(key.as_bytes()))))
    }

    /// The kept picture of `key` at `size` (None: not kept, damaged, or another key's).
    pub fn read(key: &str, size: (u32, u32)) -> Option<Image> {
        let b = std::fs::read(path(key)?).ok()?;
        let rest = b.strip_prefix(MAGIC.as_slice())?;
        let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let (k, px) = rest.get(4..)?.split_at_checked(n)?;
        if k != key.as_bytes() || px.len() != (size.0 * size.1 * 4) as usize {
            return None;
        }
        Some(Image {
            width: size.0,
            height: size.1,
            rgba: px.to_vec(),
        })
    }

    /// Keeps `img` under `key` (atomically: a reader sees the old file or the new one).
    pub fn write(key: &str, img: &Image) {
        let Some(p) = path(key) else { return };
        let mut b = Vec::with_capacity(MAGIC.len() + 4 + key.len() + img.rgba.len());
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&(key.len() as u32).to_le_bytes());
        b.extend_from_slice(key.as_bytes());
        b.extend_from_slice(&img.rgba);
        if let Err(e) = ovol::io::write_atomic(&p, &b) {
            crate::log(&format!("picture cache {}: {e}", p.display()));
        }
    }
}
