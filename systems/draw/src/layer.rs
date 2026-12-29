//! Draw layers (LAYERS): which layer a record material
//! draws on.
//!
//! The renderer owns the draw order (`engine_render::MaterialDesc::layer`): opaque and clipped draws go in passes by
//! layer, lower first, and layer k draws k depth-bias steps nearer the camera. The titles' own orders only seed it,
//! as data already in the records:
//!
//! * `Material::draw_layer` as the record holds it: GT2 cars' ranks (decals laid exactly onto the surface they
//!   belong to, rank 1 + the surface's; inner panels laid back under at -1; content/titles/gt2/src/draw/layers.rs), GT4
//!   course materials put a layer under (-1).
//! * Otherwise a PS1 course face's ordering-table group ([`Ps1Sort`] with the farthest-corner rule): GT1 and GT2
//!   sort a track face at its farthest corner plus 2 m per group step, so a face of a lower group lands nearer in
//!   the table and is drawn over a coplanar face of a higher group (road lines, curbs and painted grids over the
//!   road). The group becomes a layer: group g draws on layer `-g`. Trackside model faces (nearest corner, or the
//!   farthest + 12 m for ground pieces) keep layer 0: GT2's rule for them is not a plane order.
//!
//! The GT3 / GT4 course order (the program's draw order within a plane) is
//! `Cell.draw` / `Course.resident_draw` (`CellDrawFacts`, written by GT3 data version 9 and GT4 data version 12 with
//! `title_disc::layers`): a per-range layer added to the material's ([`with_range`]).

use ovol::models::records::material::{Material, Ps1Sort, SortRule};

/// The lowest and highest layer the renderer takes (`engine_render::MAX_LAYER`).
pub const MAX: i8 = engine_render::MAX_LAYER;

/// One PS1 ordering-table group step, meters of sort bias (GT1 / GT2 track faces: 2 m a group).
pub const PS1_GROUP_M: f32 = 2.0;

/// The draw layer of a record material (None: no material, layer 0).
pub fn draw_layer(m: Option<&Material>) -> i8 {
    let Some(m) = m else { return 0 };
    if m.draw_layer != 0 {
        return m.draw_layer.clamp(-MAX, MAX);
    }
    m.ps1_sort.as_ref().map_or(0, ps1_group_layer)
}

/// A PS1 face's layer from its ordering-table group: `-group` for farthest-corner faces with a whole group bias
/// under the 12 m model rule, else 0.
pub fn ps1_group_layer(s: &Ps1Sort) -> i8 {
    if s.rule != SortRule::Corners || !(0.0..12.0).contains(&s.bias) {
        return 0;
    }
    let g = s.bias / PS1_GROUP_M;
    if g.fract() != 0.0 {
        return 0;
    }
    -(g as i8).min(MAX)
}

/// A material's layer with a range's own layer added (the course draw facts, `CellDrawFacts`; 0 when none is given),
/// within the renderer's range.
pub fn with_range(material: i8, range: i8) -> i8 {
    material.saturating_add(range).clamp(-MAX, MAX)
}

#[cfg(test)]
pub(crate) mod tests;
