//! The listing commands: the catalogs' cars and courses, a car's parts, a course's materials, one texture.

use std::path::Path;

use ovol::models::container::kind::Kind;

use crate::common::{Res, catalogs, open_root, read};
use crate::view::saved;

/// A course's materials in short: how many share each (vertex color rule, base color, alpha, sampler).
pub fn materials(args: &[String]) -> Res<()> {
    use ovol::models::records::course::Course;
    let [root, id] = args else {
        return Err("usage: render-check materials <root> <course id>".into());
    };
    let o = open_root(Path::new(root))?;
    let c: Course = read(&o, id, Kind::Course, 0)?.ok_or("no such course")?;
    let mut n = std::collections::BTreeMap::<String, u32>::new();
    for m in &c.materials {
        let k = format!(
            "vc {:?} base {:?} alpha {:?} sampler {:?} textured {} two-sided {} self-lit {}",
            m.vertex_color,
            m.base_color,
            m.alpha,
            m.sampler,
            m.texture.is_some(),
            m.double_sided,
            m.self_lit
        );
        *n.entry(k).or_default() += 1;
    }
    for (k, v) in n {
        println!("{v:>6}  {k}");
    }
    println!(
        "scene {:?}",
        c.scene.as_ref().map(|s| (
            &s.sky.name,
            s.sky.above,
            s.sky.below,
            s.reflection,
            s.crs_flags,
            s.car_light
        ))
    );
    println!(
        "lighting {:?}, exposure {:?}",
        c.lighting.as_ref().map(|l| (&l.car_lights, &l.scene_lights, &l.fog)),
        c.exposure
    );
    for g in &c.resident {
        let p: Vec<_> = g.instances.iter().map(|i| format!("{:?}", i.placement)).collect();
        println!("resident {:?}: {} meshes, instances {:?}", g.name, g.meshes.len(), p);
    }
    Ok(())
}

/// One texture of an item's TexSet through one palette, as a PNG.
pub fn texture(args: &[String]) -> Res<()> {
    use ovol::models::records::texture::TexSet;
    let [root, id, k, pal, out] = args else {
        return Err("usage: render-check texture <root> <id> <texture> <palette> <out.png>".into());
    };
    let o = open_root(Path::new(root))?;
    let ts: TexSet = read(&o, id, Kind::TexSet, 0)?.ok_or("no TexSet")?;
    let k: usize = k.parse().map_err(|e| format!("texture: {e}"))?;
    let t = ts.textures.get(k).ok_or("no such texture")?;
    let (img, rep) = draw::texture_image(t, pal.parse().map_err(|e| format!("palette: {e}"))?)?;
    eprint!("{rep}");
    let mut alpha = std::collections::BTreeMap::<u8, u32>::new();
    for a in img.rgba.iter().skip(3).step_by(4) {
        *alpha.entry(*a).or_default() += 1;
    }
    eprintln!(
        "{} {}x{}, texel alpha (value: count): {alpha:?}",
        t.name, img.width, img.height
    );
    saved(Path::new(out), img.width, img.height, &img.rgba)
}

/// `list <root> [cars|courses] [text]`: volume, id and name of each car or course, those holding `text` only.
pub fn list(args: &[String]) -> Res<()> {
    let root = args.first().ok_or("usage: render-check list <root> [cars|courses] [text]")?;
    let which = args.get(1).map(String::as_str).unwrap_or("cars");
    let text = args.get(2).map(|s| s.to_lowercase());
    let o = open_root(Path::new(root))?;
    for (vol, cat) in catalogs(&o)? {
        let first = |names: &[(String, String)]| names.first().map(|n| n.1.clone()).unwrap_or_default();
        let rows: Vec<(String, String)> = match which {
            "cars" => cat.cars.iter().map(|c| (c.id.clone(), first(&c.description.names))).collect(),
            "courses" => cat.courses.iter().map(|c| (c.id.clone(), first(&c.names))).collect(),
            w => return Err(format!("list {w}: cars or courses")),
        };
        for (id, name) in rows {
            let shown = |t: &String| id.contains(t.as_str()) || name.to_lowercase().contains(t.as_str());
            if text.as_ref().is_none_or(shown) {
                println!("{vol}\t{id}\t{name}");
            }
        }
    }
    Ok(())
}

/// A car's drawing data in short: each placed part's mesh, ranges, materials and texture references.
pub fn parts(args: &[String]) -> Res<()> {
    use ovol::models::records::car::Car;
    use ovol::models::records::texture::{Pixels, TexSet};
    let [root, id] = args else {
        return Err("usage: render-check parts <root> <car id>".into());
    };
    let o = open_root(Path::new(root))?;
    let car: Car = read(&o, id, Kind::Car, 0)?.ok_or("no such car")?;
    let ts: Option<TexSet> = read(&o, id, Kind::TexSet, 0).ok().flatten();
    let v = &car.visual;
    println!("lods {:?}", v.lods);
    println!("paints {:?}", v.paints);
    if let Some(ts) = &ts {
        for (k, t) in ts.textures.iter().enumerate() {
            let p = match &t.pixels {
                Pixels::Palette { bits, palettes, .. } => format!("palette {bits} bits, {} palettes", palettes.len()),
                Pixels::Bc { format, .. } => format!("{format:?}"),
                Pixels::Rgba8(_) => "rgba8".into(),
            };
            println!("texture {k} {} {}x{} mips {} {p}", t.name, t.width, t.height, t.mips);
        }
    }
    println!("wheels {:?}", v.wheels);
    println!("lights {:?}", v.lights);
    if let Some(pl) = &car.paint_lighting {
        for (k, t) in pl.body.iter().enumerate() {
            println!("paint lighting {k}: {t:?}");
        }
    }
    for (k, m) in v.body.materials.iter().enumerate() {
        println!(
            "material {k} {:?} tex {:?} variants {} alpha {:?} vc {:?} sides2 {} layer {:?} sort {:?} base {:?} \
             paint_slot {:?} gs {:?} reflection {:?} emissive {:?} alt {:?} light {:?} self_lit {} when_braking {:?}",
            m.name,
            m.texture,
            m.variants.len(),
            m.alpha,
            m.vertex_color,
            m.double_sided,
            m.layer_kind,
            m.ps1_sort.as_ref().map(|s| (s.cull, s.front_ccw)),
            m.base_color,
            m.paint_slot,
            m.gs,
            m.reflection,
            m.emissive,
            m.alt,
            m.light,
            m.self_lit,
            m.when_braking
        );
    }
    for i in &v.body.parts {
        let m = v.body.meshes.get(i.mesh as usize);
        println!(
            "part {:?} mesh {} lod {:?} variant {} flags {} placement {:?} origin {:?} linear {:?} ranges {:?}",
            i.name,
            i.mesh,
            i.lod,
            i.variant,
            i.flags,
            i.placement,
            i.origin,
            i.linear,
            m.map(|m| m
                .ranges
                .iter()
                .map(|r| (r.material, r.band, r.count / 3))
                .collect::<Vec<_>>())
        );
    }
    Ok(())
}

