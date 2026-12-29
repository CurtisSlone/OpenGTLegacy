//! Classes from what the content says: the surface under a material's flat faces, the layer it sits on (a resident
//! group, a scene kind), its placement (sprites, camera-centered). Plain geometry (flat, vertical, height above the
//! road) decides only where the content says nothing, and those classes are marked as guesses. Texture names are
//! not used: no title's course textures carry a name that says what they show.

use std::collections::BTreeMap;

use crate::scan::Use;

/// The classes, in report order.
pub const CLASSES: [&str; 14] = [
    "road",
    "kerb",
    "grass",
    "gravel",
    "sand_dirt",
    "wall_rail",
    "facade",
    "foliage",
    "sign",
    "terrain",
    "sky",
    "backdrop",
    "prop",
    "other",
];

/// A class and how it was found.
#[derive(Clone, Debug)]
pub struct Verdict {
    pub class: &'static str,
    /// What decided it: `surface`, `layer:<name>`, `placement:<name>`, `geometry`.
    pub basis: String,
    /// True when the class is a guess (geometry, a surface table that is only a lead, or a sprite read as foliage).
    pub guessed: bool,
}

fn share(map: &BTreeMap<String, f64>, total: f64) -> Option<(String, f64)> {
    let (k, v) = map.iter().max_by(|a, b| a.1.total_cmp(b.1))?;
    (total > 0.0).then(|| (k.clone(), v / total))
}

fn ground_class(g: &str) -> &'static str {
    match g {
        "Tarmac" => "road",
        "Kerb" => "kerb",
        "Grass" => "grass",
        "Gravel" => "gravel",
        "Sand" | "Dirt" | "Offroad" => "sand_dirt",
        "OutOfBounds" | "Nothing" => "terrain",
        _ => "road",
    }
}

/// The class of a material region from its totals. `surface_lead`: the title's surface codes are a lead, not
/// proved (GT1). `clear`: the share of see-through texels.
pub fn classify(u: &Use, clear: f64, surface_lead: bool) -> Verdict {
    let total = u.area.max(1e-9);
    let layer = share(&u.layers, total);
    let placements: u64 = u.placements.values().sum();
    let top_place = u.placements.iter().max_by_key(|x| *x.1).map(|(k, v)| (k.clone(), *v));
    let v = |class: &'static str, basis: String, guessed: bool| Verdict { class, basis, guessed };

    // 1. the sky and the backdrop: their resident groups, or camera-centered placement
    if let Some((l, s)) = &layer
        && *s >= 0.5
    {
        match l.as_str() {
            "group:sky" => return v("sky", "layer:group:sky".into(), false),
            "group:parallax" | "group:far" | "kind:far" => return v("backdrop", format!("layer:{l}"), false),
            _ => {}
        }
    }
    if let Some((p, n)) = &top_place
        && p == "CameraCentred"
        && *n * 2 >= placements
    {
        return v("sky", "placement:CameraCentred".into(), false);
    }
    // 2. the surface under its flat faces (the physics road)
    let on: f64 = u.on_road.values().sum();
    if u.up >= 0.5 * total
        && on >= 0.5 * u.up
        && let Some((g, _)) = share(&u.on_road, on)
    {
        let unknown = g == "Unknown" || g == "unknown";
        return v(ground_class(&g), format!("surface:{g}"), surface_lead || unknown);
    }
    // 3. sprites
    if let Some((p, n)) = &top_place
        && matches!(p.as_str(), "SpriteYaw" | "SpriteScreen" | "CameraAligned")
        && *n * 2 >= placements
    {
        return v("foliage", format!("placement:{p}"), true);
    }
    // 4. the layer the content puts it on
    if let Some((l, s)) = &layer
        && *s >= 0.5
    {
        let c = match l.as_str() {
            "kind:road" => Some("road"),
            "kind:ground" => Some("terrain"),
            "kind:walls" => Some("wall_rail"),
            "kind:buildings" => Some("facade"),
            "kind:trees" | "group:foliage" | "group:sprites" => Some("foliage"),
            "kind:signs" => Some("sign"),
            "kind:sky" => Some("sky"),
            _ => None,
        };
        if let Some(c) = c {
            // GT2's sprites group holds every sprite (trees, crowds, lamps): foliage is a guess there
            return v(c, format!("layer:{l}"), l == "group:sprites");
        }
    }
    // 5. plain geometry (guesses)
    let flat = u.up / total;
    let vert = u.vertical / total;
    if flat >= 0.6 {
        return v("terrain", "geometry:flat".into(), true);
    }
    if vert >= 0.5 {
        if clear >= 0.25 {
            return v("foliage", "geometry:vertical, see-through".into(), true);
        }
        let band = u
            .bands
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|x| *x.0)
            .unwrap_or("far");
        let c = match band {
            "panel" => "sign",
            "low" => "wall_rail",
            _ => "facade",
        };
        return v(c, format!("geometry:vertical {band}"), true);
    }
    if let Some((l, _)) = &layer
        && (l == "kind:props" || l == "cell:model")
    {
        return v("prop", format!("layer:{l}"), true);
    }
    v("other", "none".into(), true)
}
