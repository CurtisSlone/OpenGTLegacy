//! A course's drawing records put together: the head (cells' bounds, materials, shared meshes, the resident
//! groups parallax, sky and sprites, the scene), its texture set and its cells, as the converted OVol holds them.

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::course::{
    CarLightRow, Cell, Course, DrawSections, Group, Parallax, ParallaxLayer, Reflection, Scene, Sky,
};
use ovol::models::records::material::{Material, Sampler, VertexColor, Wrap};
use ovol::models::records::origin::Input;
use ovol::models::records::texture::{TexRef, TexSet};

use super::tex::{Image, Vram, page_name, textures};
use super::view::{LMat, Loaded};
use super::{cells, exclusive, parallax, scene};
use crate::draw::tim;

/// The view's images: each (page, palette) it draws with, in load order.
pub fn view_images(vram: &Vram, view: &Loaded) -> Vec<Image> {
    view.textures
        .iter()
        .map(|&(tpage, clut)| Image {
            name: page_name(tpage, clut),
            width: 256,
            height: 256,
            rgba: vram.page(tpage, clut),
        })
        .collect()
}

/// A loaded material as a record material; `map` takes its image number to its place in the texture set.
pub fn material(m: &LMat, map: &[TexRef]) -> Material {
    Material {
        name: m.name.clone(),
        base_color: [1.0; 4],
        texture: m.texture.and_then(|t| map.get(t).copied()),
        variants: Vec::new(),
        paint_slot: None,
        gloss: None,
        metal: None,
        clear_coat: None,
        sampler: Sampler::Nearest,
        wrap: [Wrap::Clamp; 2],
        alpha: m.alpha,
        vertex_color: if m.ps1_colors {
            VertexColor::Ps1
        } else {
            VertexColor::Modulate
        },
        double_sided: m.double_sided,
        depth_write: m.depth_write,
        reflection: None,
        emissive: None,
        alt: None,
        light: None,
        draw_layer: 0,
        layer_kind: None,
        ps1_sort: m.ps1_sort,
        course: None,
        gs: None,
        self_lit: false,
        when_braking: None,
    }
}

/// A course's records: its head, its texture set and its cells.
pub struct Drawn {
    pub course: Course,
    pub textures: TexSet,
    pub cells: Vec<Cell>,
    /// The files read besides the course's own `.tro` and `.trp`, in reading order: the `.crsinfo`, the sky's
    /// `.bso` and `.bsp`, `crstim.arc` (named inflated; no SHA-256: the disc parts hold each file's).
    pub inputs: Vec<Input>,
}

/// A loaded group as a resident group; its materials start at `first_material` in the head.
fn group(name: &str, g: &scene::Loaded, first_material: usize) -> Group {
    Group {
        name: name.to_string(),
        meshes: g
            .meshes
            .iter()
            .map(|m| {
                let mut r = cells::mesh(m);
                for d in &mut r.ranges {
                    d.material += first_material as u32;
                }
                r
            })
            .collect(),
        instances: g
            .instances
            .iter()
            .map(|(i, place)| {
                let mut r = cells::instance(i, i.mesh as u32);
                r.placement = *place;
                r
            })
            .collect(),
    }
}

/// A GPU fill word's color (code 0x28 in the top byte).
fn fill_rgb(w: u32) -> [u8; 3] {
    [w as u8, (w >> 8) as u8, (w >> 16) as u8]
}

/// A BGR555 color as RGB888 (each channel's top bits repeated below).
fn rgb555(c: u16) -> [u8; 3] {
    let x = |v: u16| ((v << 3) | (v >> 2)) as u8;
    [x(c & 31), x((c >> 5) & 31), x((c >> 10) & 31)]
}

/// The reflection image a course's `.crsinfo` flags pick (ovl0 80027460): dusk (0x02) over night (0x01).
fn reflection(flags: u16) -> Reflection {
    if flags & 2 != 0 {
        Reflection::Dusk
    } else if flags & 1 != 0 {
        Reflection::Night
    } else {
        Reflection::Day
    }
}

/// Builds course `stem`'s drawing records from the disc.
pub fn build(disc: &dyn DiscFiles, stem: &str) -> Result<Drawn, Error> {
    let id = super::id(stem);
    let t = super::tro(disc, stem)?;
    let vram = Vram::of_trp(&super::file(disc, stem, "trp")?).map_err(|e| Error(format!("{stem}.trp: {}", e.0)))?;
    let view = super::view::view(&t);
    let route = cells::split(&t, &view);
    let row = scene::CrsRow::of(disc, stem)?;
    let flags = row.flags()?;
    let sky = scene::sky_of(disc, &row)?.ok_or_else(|| Error(format!("{stem}: its sky is not in this image")))?;
    let par = parallax::build(&sky.name, &scene::sky_faces(&sky.bso), &sky.vram)
        .ok()
        .flatten();
    let arc = disc
        .file("crstim.arc")
        .ok_or_else(|| Error("crstim.arc: not in this image".into()))?;
    let flare = tim::gt_arc(&arc)?.into_iter().next();
    let mut inputs = vec![Input {
        name: row.path.clone(),
        sha: None,
    }];
    inputs.extend(sky.inputs.iter().cloned());
    inputs.push(Input {
        name: "crstim.arc".into(),
        sha: None,
    });
    let mut groups: Vec<(&str, scene::Loaded)> = Vec::new();
    if let Some(p) = &par {
        groups.push(("parallax", scene::parallax_group(p)));
    }
    groups.push(("sky", scene::sky_group(&sky)));
    groups.push(("sprites", scene::sprites_group(&t, &vram, flare.as_ref())));
    // images: the view's, then each group's; materials likewise
    let mut images = view_images(&vram, &view);
    let mut first_image = Vec::new();
    for (_, g) in &groups {
        first_image.push(images.len());
        images.extend(g.images.iter().map(|i| Image {
            name: i.name.clone(),
            width: i.width,
            height: i.height,
            rgba: i.rgba.clone(),
        }));
    }
    let (tex, map) = textures(&images);
    let mut materials: Vec<Material> = view.materials.iter().map(|m| material(m, &map)).collect();
    let mut resident = Vec::new();
    for (k, (name, g)) in groups.iter().enumerate() {
        let first = materials.len();
        materials.extend(g.materials.iter().map(|m| material(m, &map[first_image[k]..])));
        resident.push(group(name, g, first));
    }
    let hide = exclusive::hide_lists(&t);
    let objects = exclusive::object_hides(&t, &hide);
    let lights = row.light_rows()?;
    let scene = Scene {
        crs_index: row.index as u16,
        crs_flags: flags,
        car_light: lights.map(|(c, f)| CarLightRow {
            rgb: rgb555(c),
            factor_4_12: f,
        }),
        sky: Sky {
            index: sky.index,
            name: sky.name.clone(),
            above: fill_rgb(sky.bso.color_a),
            below: fill_rgb(sky.bso.color_b),
        },
        reflection: reflection(flags),
        parallax: par.as_ref().map(|p| Parallax {
            layers: p
                .layers
                .iter()
                .map(|(name, rows)| ParallaxLayer {
                    name: name.clone(),
                    rows: rows.map(|r| r as u32),
                })
                .collect(),
            scale: parallax::SCALE as u32,
            size: p.size.map(|x| x as u32),
        }),
        draw: DrawSections {
            cell_m: exclusive::CELL as f32,
            min_cells: exclusive::MIN_CELLS,
            object_gap_m: exclusive::OBJECT_GAP,
            object_min_cells: exclusive::OBJECT_MIN_CELLS,
            groups: exclusive::group_masks(&t),
            hide: hide.iter().map(|h| h.iter().map(|&s| u32::from(s)).collect()).collect(),
            objects: objects
                .iter()
                .map(|o| o.iter().map(|x| x.map(u32::from)).collect())
                .collect(),
        },
    };
    let course = Course {
        id,
        names: super::names::CrsTable::read(disc)?.names(stem),
        length_m: Some(route.length_m),
        cells: route.infos,
        materials,
        shared: route.shared,
        resident,
        lods: Vec::new(),
        scene: Some(scene),
        lighting: None,
        exposure: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    };
    Ok(Drawn {
        course,
        textures: TexSet { textures: tex },
        cells: route.cells,
        inputs,
    })
}
