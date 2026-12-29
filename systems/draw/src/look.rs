//! Looks (S1 contracts, strategy): what a title's records mean for the renderer, one strategy per title.
//!
//! The adapter ([`crate::load_car`], [`crate::load_course`]) fills a renderer material from the record fields every
//! title shares (texture, base color, sampler, wrap, alpha, vertex color rule, sides, depth write, self-lit) and
//! then asks the item's [`Look`] for the title's own rules: which materials it leaves out, what it changes on a
//! material (culling by the PS1 ordering-table rule, a GT3 paint's color), and what frame a course asks for (its
//! car light, exposure, background). No other code in this crate branches on a title.
//!
//! The look is chosen per item: by the volume the item's record is in ([`Title::of_volume`]), or by the caller
//! ([`crate::CarOptions::look`], [`crate::CourseOptions::look`]). An item in no title's volume (`gtl`) draws with
//! [`PlainLook`]: the shared fields only.
//!

use engine_render::{
    AlphaMode, BlendMode, Cull, DirLight, Filter, Knee, Light, LightRow, MaterialDesc, Shading, TextureId, UvSource,
    VertexColorMode, Wrap,
};
use ovol::models::container::volume::VolumeName;
use ovol::models::records::car::LitMaterial;
use ovol::models::records::course::{Course, Lighting, Zone, ZoneBit};
use ovol::models::records::material::{self as m, Material};

use crate::Report;

/// A title whose look an item takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Title {
    Gt1,
    Gt2,
    Gt3,
    Gt4,
}

impl Title {
    /// The title of a volume (None: `gtl` and `meta`, which hold no title's content).
    pub fn of_volume(v: VolumeName) -> Option<Title> {
        match v {
            VolumeName::Gt1 => Some(Title::Gt1),
            VolumeName::Gt2 => Some(Title::Gt2),
            VolumeName::Gt3 => Some(Title::Gt3),
            VolumeName::Gt4 => Some(Title::Gt4),
            VolumeName::Gtl | VolumeName::Meta | VolumeName::Game => None,
        }
    }

    /// The title's look.
    pub fn look(self) -> &'static dyn Look {
        match self {
            Title::Gt1 => &Ps1Look { title: Title::Gt1 },
            Title::Gt2 => &Ps1Look { title: Title::Gt2 },
            Title::Gt3 => &Gt3Look,
            Title::Gt4 => &Gt4Look,
        }
    }
}

/// The look of an item whose title is `title` (None: [`PlainLook`]).
pub fn look_of(title: Option<Title>) -> &'static dyn Look {
    match title {
        Some(t) => t.look(),
        None => &PlainLook,
    }
}

/// What the frame should be for an item: each None leaves the caller's (or a decorator's) choice.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameLook {
    /// The light (cars drawn on a course: its car light).
    pub light: Option<Light>,
    /// The frame's exposure (a light above is already divided by it).
    pub exposure: Option<f32>,
    /// The background (RGB).
    pub background: Option<[f32; 3]>,
}

/// What a look may read when it shades a material, besides the material.
#[derive(Clone, Copy, Debug)]
pub struct ShadeCx<'a> {
    /// The drawn mesh set's lighting tables per paint (a car's `paint_lighting`; None: none).
    pub paint_lighting: Option<&'a [Vec<LitMaterial>]>,
    /// The paint drawn (an instance variant; 0: the base).
    pub variant: u32,
    /// Every face drawn from both sides (the caller's winding check).
    pub two_sided: bool,
    /// The material is built for a braking car (the item's braking variant, [`crate::ItemState::Braking`]).
    pub braking: bool,
    /// The light mask of the texture drawn (`Material::light`, the paint's or the braking texture's), decoded by
    /// the adapter; None: the record holds none.
    pub light_mask: Option<TextureId>,
    /// The material's own reflection map (`Material::reflection`), decoded by the adapter; None: none.
    pub reflection_map: Option<TextureId>,
}

impl ShadeCx<'_> {
    /// A context with nothing but the paint (tests, callers that build one material).
    pub const PLAIN: ShadeCx<'static> = ShadeCx {
        paint_lighting: None,
        variant: 0,
        two_sided: false,
        braking: false,
        light_mask: None,
        reflection_map: None,
    };
}

/// A texture in another record: content `id`'s `TexSet`, texture `texture` (palette 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapRef {
    pub id: &'static str,
    pub texture: u32,
}

/// A pass the look draws over a material's ranges: its material and its strength (the decorator's tint).
#[derive(Clone, Debug, PartialEq)]
pub struct PassLook {
    pub material: MaterialDesc,
    pub strength: f32,
}

/// A title's look: the strategy the adapter asks for the title's own drawing rules. Implementations hold no state;
/// one per title ([`Title::look`]) and [`PlainLook`].
pub trait Look: Sync {
    /// The look's name (logs, reports).
    fn name(&self) -> &'static str;

    /// Whether a material is left out (never drawn here) in the state `cx` says (braking or not), with why (the
    /// adapter notes it in the report).
    fn leaves_out(&self, _material: &Material, _cx: &ShadeCx<'_>) -> Option<&'static str> {
        None
    }

    /// The title's rules on a renderer material the adapter filled from the shared fields. Called once per
    /// material, paint, band and state, in the order materials are created.
    fn shade(&self, _material: &Material, _cx: &ShadeCx<'_>, _desc: &mut MaterialDesc, _report: &mut Report) {}

    /// The reflection pass over a material's ranges (None: it reflects nothing): its material, drawn over the
    /// ranges at their depth by a decorator ([`crate::CarReflection`]), and its strength. `desc` is the material as
    /// [`Look::shade`] left it.
    fn reflection(&self, _material: &Material, _cx: &ShadeCx<'_>, _desc: &MaterialDesc) -> Option<PassLook> {
        None
    }

    /// The frame a course asks for under this look (a car's frame comes from the course it is drawn on).
    fn course_frame(&self, _course: &Course, _report: &mut Report) -> FrameLook {
        FrameLook::default()
    }

    /// The reflection map a course gives the cars drawn on it (None: the cars keep their own, or the records hold
    /// none for this title).
    fn car_reflection_map(&self, _course: &Course) -> Option<MapRef> {
        None
    }

    /// The car light row `class` of a course (the palette light of the cars on that kind of road; None: the title
    /// has no rows, or the course holds none).
    fn car_light_row(&self, _course: &Course, _class: usize) -> Option<LightRow> {
        None
    }

    /// Whether a car's light rows darken every texel when its record holds no light mask (GT1: its cars have no
    /// mask, and GT1's palette light moves the whole car). Default: no (an unmasked material keeps its texels).
    fn car_rows_cover_all(&self) -> bool {
        false
    }

    /// Whether a car material draws a tire's tread (for `LookOverrides::tread`, the tread color left open).
    /// Default: no material is.
    fn is_tread(&self, _material: &Material) -> bool {
        false
    }

    /// Where a course's map image (its `Ui2d` record, piece `minimap`) lies in the world: a rule in the title's
    /// code, held by no record (None: the title has no course maps, or its rule is not known).
    fn course_map_frame(&self) -> Option<MapFrame> {
        None
    }

    /// The zone bits of `Physics.road_flags` the title's own code knows, for a record whose `surfaces` is None
    /// (records that carry `surfaces` say it themselves). Empty: none known.
    fn zone_bits(&self) -> Vec<ZoneBit> {
        Vec::new()
    }

    /// What an AI line of `kind` is for, in the title's numbering (None: not known; GT3's pit lines come from the
    /// record's `pit_lines`).
    fn ai_line_role(&self, _kind: u8) -> Option<LineRole> {
        None
    }
}

/// Where a course's map image lies in the world (OVol's frame): texel (u, v) covers x = (u - `center[0]`) x
/// `meters_per_texel`, z = (v - `center[1]`) x `meters_per_texel` (x to the right, z down the image).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapFrame {
    /// The texel at the world's origin (x = 0, z = 0).
    pub center: [f32; 2],
    pub meters_per_texel: f32,
}

/// What an AI line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineRole {
    /// The main racing line.
    Racing,
    /// A passing line.
    Passing,
    /// The way into the pit lane.
    PitEntry,
    /// The pit lane.
    PitLane,
    /// The pit stops (GT3: entry, the boxes, exit).
    PitStop,
    /// The line that picks a side (GT2 kind 5).
    SideSelector,
}

impl LineRole {
    /// A short name (legends, logs).
    pub fn name(self) -> &'static str {
        match self {
            LineRole::Racing => "racing line",
            LineRole::Passing => "passing line",
            LineRole::PitEntry => "pit entry",
            LineRole::PitLane => "pit lane",
            LineRole::PitStop => "pit stops",
            LineRole::SideSelector => "side selector",
        }
    }

    /// A pit line.
    pub fn is_pit(self) -> bool {
        matches!(self, LineRole::PitEntry | LineRole::PitLane | LineRole::PitStop)
    }
}

/// No title's rules: the shared material fields only, and a frame left to the caller.
#[derive(Clone, Copy, Debug)]
pub struct PlainLook;

impl Look for PlainLook {
    fn name(&self) -> &'static str {
        "plain"
    }
}

/// GT2's car reflection maps: the base records' `TexSet` (`crstim.arc` elements 3, 4, 5 as textures 0, 1, 2).
pub const GT2_REFLECTION_MAPS: &str = "gt2-env";

/// GT1 and GT2 (PS1): faces culled by their ordering-table rule, the sky's fill below the horizon as the background.
/// Nothing is lit by a direction (GT2; GT1: the cars' textured faces are
/// raw): cars draw their texels as stored, darkened only by the course's palette light (the car light rows, GT2's
/// masks), with the reflection pass over the reflective faces (GT2: `Material::reflection`, a sphere map added at
/// 96 / 128).
#[derive(Clone, Copy, Debug)]
pub struct Ps1Look {
    pub title: Title,
}

impl Look for Ps1Look {
    fn name(&self) -> &'static str {
        match self.title {
            Title::Gt1 => "gt1",
            _ => "gt2",
        }
    }

    fn shade(&self, material: &Material, cx: &ShadeCx<'_>, desc: &mut MaterialDesc, report: &mut Report) {
        // no directional light: the texel (times the vertex color) as the PS1 draws it
        if desc.lit {
            desc.lit = false;
            report.note("material lit: drawn unlit (the PS1 titles light no face by a direction)");
        }
        // the car light rows move the texels the mask marks (GT2's palette light; GT1's car records hold no mask)
        desc.light_mask = cx.light_mask;
        // the PS1's per-face culling, its front from the record (OVol's frame); a two-sided material (or the
        // caller's two-sided check) stays two-sided
        if material.double_sided || cx.two_sided {
            return;
        }
        if let Some(s) = &material.ps1_sort {
            desc.cull = match (s.cull, s.front_ccw) {
                (true, true) => Cull::BackCcw,
                (true, false) => Cull::BackCw,
                (false, _) => Cull::None,
            };
        }
    }

    fn reflection(&self, material: &Material, cx: &ShadeCx<'_>, desc: &MaterialDesc) -> Option<PassLook> {
        let (_, strength) = material.reflection.as_ref()?;
        let map = cx.reflection_map?;
        // GT2 (resident 800616A8): before the face, a semi-transparent prim in blend mode 1 (additive) over the
        // same corners, its UVs from the view-space normal into the 128 x 128 map, colored by the clean car's
        // strength (96 / 128 = the record's 0.75). Texel 0 (alpha 0) is not drawn; the map's other texels carry
        // the STP bit, so all of them add. Smooth sampling (the remaster's look) and the face's own culling.
        Some(PassLook {
            material: MaterialDesc {
                texture: Some(map),
                base_color: [1.0; 4],
                filter: Filter::Linear,
                wrap: [Wrap::Clamp; 2],
                alpha: AlphaMode::Blend {
                    mode: BlendMode::Add,
                    stp: false,
                },
                vertex_color: VertexColorMode::Ignore,
                cull: desc.cull,
                depth_write: Some(false),
                lit: false,
                shading: Some(Shading::reflection(GT2_REFLECTION_F0, Some(GT2_PAINT_KNEE), desc.vertex_color)),
                uv: UvSource::SphereMap,
                light_mask: desc.texture,
                layer: desc.layer,
                own_light: None,
                ground: false,
            },
            strength: *strength,
        })
    }

    fn course_frame(&self, course: &Course, report: &mut Report) -> FrameLook {
        let mut f = FrameLook::default();
        if let Some(s) = &course.scene {
            f.background = Some(s.sky.below.map(|c| c as f32 / 255.0));
            report.note("course sky fills: the fill below the horizon as the background, the fill above not drawn");
        }
        f
    }

    fn car_reflection_map(&self, course: &Course) -> Option<MapRef> {
        // GT2 (ovl0 80027460): the course's flags pick crstim.arc element 3 (day), 4 (dusk) or 5 (night). GT1's
        // map is the course's own refrect.tim, which no record holds.
        match self.title {
            Title::Gt2 => course.scene.as_ref().map(|s| MapRef {
                id: GT2_REFLECTION_MAPS,
                texture: s.reflection.element().saturating_sub(3),
            }),
            _ => None,
        }
    }

    fn car_light_row(&self, course: &Course, class: usize) -> Option<LightRow> {
        // GT2 (resident 80067870): the paint moves toward the row's color by factor / 4096, its keep bits
        // excepted (the masks); row 3 is all black and has no record
        let r = course.scene.as_ref()?.car_light.get(class)?;
        Some(LightRow {
            color: r.rgb.map(|c| c as f32 / 255.0),
            factor: r.factor_4_12.min(4096) as f32 / 4096.0,
        })
    }

    fn car_rows_cover_all(&self) -> bool {
        // GT1's car records hold no mask; legacy's GT1 cars take the rows on every texel
        self.title == Title::Gt1
    }

    fn is_tread(&self, material: &Material) -> bool {
        // GT2's installer names the tread strips' materials "<texture> tread", "... tread sidewall" and "... tread
        // inner sidewall" (content/titles/gt2 draw/view.rs: the strips GT2 builds at load, 80061108); GT1's tires are
        // in the body's texture, no material of their own
        self.title == Title::Gt2 && material.name.contains(" tread")
    }

    fn course_map_frame(&self) -> Option<MapFrame> {
        // GT2 (ovl0 80029010): a car's dot at 48 + (163 X >> 12) across the
        // 96 x 96 map, X in whole meters; z the same way down the image. A constant in the code, in no file.
        match self.title {
            Title::Gt2 => Some(MapFrame {
                center: [48.0, 48.0],
                meters_per_texel: 4096.0 / 163.0,
            }),
            _ => None,
        }
    }

    fn zone_bits(&self) -> Vec<ZoneBit> {
        // GT2's road face word 1 bits 25 and 26 (`road_flags` values 1 and 2): bit 26 is the pit lane;
        // bit 25's use is not named
        match self.title {
            Title::Gt2 => vec![
                ZoneBit {
                    bit: 0x01,
                    zone: Zone::Unknown,
                },
                ZoneBit {
                    bit: 0x02,
                    zone: Zone::Pit,
                },
            ],
            _ => Vec::new(),
        }
    }

    fn ai_line_role(&self, kind: u8) -> Option<LineRole> {
        // GT2's line kinds (content/titles/gt2 course/tro.rs): 6 the racing line, 1 and 2 passing, 3 pit entry, 4 pit
        // lane, 5 side selector. GT1's numbering is not proved.
        match (self.title, kind) {
            (Title::Gt2, 6) => Some(LineRole::Racing),
            (Title::Gt2, 1 | 2) => Some(LineRole::Passing),
            (Title::Gt2, 3) => Some(LineRole::PitEntry),
            (Title::Gt2, 4) => Some(LineRole::PitLane),
            (Title::Gt2, 5) => Some(LineRole::SideSelector),
            _ => None,
        }
    }
}

/// GT3 (PS2 GS): the environment reflection pass and the braking-only packets left out, a paint's color from its
/// lighting material, the course's car light.
#[derive(Clone, Copy, Debug)]
pub struct Gt3Look;

impl Look for Gt3Look {
    fn name(&self) -> &'static str {
        "gt3"
    }

    fn leaves_out(&self, material: &Material, cx: &ShadeCx<'_>) -> Option<&'static str> {
        // GT3's op 0x06 switch on brakeLamps: the lit lenses only while braking (drawn with their alt texture), the
        // unbraked lenses only while not
        match material.when_braking {
            Some(true) if !cx.braking => return Some("material drawn only while braking: left out"),
            Some(false) if cx.braking => return Some("material drawn only while not braking: left out (braking)"),
            _ => {}
        }
        if material.texture.is_none()
            && material.gs.as_ref().is_some_and(|g| {
                g.depth_masked
                    && g.mode
                        == Some(m::GsMode::Blend {
                            equation: m::GsBlend::DestAlphaAdd,
                        })
            })
        {
            // the course's map (not in the car record), weighted by the frame's alpha the body pass wrote; drawn
            // as plain white it covers the body
            return Some("material environment reflection pass (no map, weighted by the frame's alpha): left out");
        }
        None
    }

    fn shade(&self, material: &Material, cx: &ShadeCx<'_>, desc: &mut MaterialDesc, report: &mut Report) {
        if !desc.lit {
            return;
        }
        // GT3's untextured lit packets show their lit byte as it is (byte / 255, the textured rule's 0x80 = 1.0
        // not applied: legacy gt3-ovol render.rs 3759-3770, GT3 Revisited car_model.md, facts)
        if desc.texture.is_none() {
            for c in &mut desc.base_color[..3] {
                *c *= 128.0 / 255.0;
            }
            report.note("material untextured lit: at the GS's untextured rule (x 128 / 255)");
        }
        gs_car_shade(material, cx, desc, report, true);
    }

    fn course_frame(&self, course: &Course, report: &mut Report) -> FrameLook {
        gs_course_frame(course, report)
    }
}

/// GT4 (PS2 GS): the frame scaled by the course's exposure and the course's car light divided by it
/// (the car light by GT3's formula).
#[derive(Clone, Copy, Debug)]
pub struct Gt4Look;

impl Look for Gt4Look {
    fn name(&self) -> &'static str {
        "gt4"
    }

    fn shade(&self, material: &Material, cx: &ShadeCx<'_>, desc: &mut MaterialDesc, report: &mut Report) {
        if desc.lit {
            gs_car_shade(material, cx, desc, report, false);
        }
    }

    fn course_frame(&self, course: &Course, report: &mut Report) -> FrameLook {
        gs_course_frame(course, report)
    }
}

/// GT3's and GT4's course frame: the first car light that is on, under the course's exposure.
fn gs_course_frame(course: &Course, report: &mut Report) -> FrameLook {
    let light = course.lighting.as_ref().and_then(|l| course_light(l, course.exposure));
    if course.lighting.is_some() && light.is_none() {
        report.note("course lighting with no car light on: the caller's light");
    }
    if course
        .lighting
        .as_ref()
        .is_some_and(|l| l.scene_lights.iter().any(|s| s.on))
    {
        report.note("course scene lights (the lit meshes' light): not applied, the course drawn pre-lit");
    }
    FrameLook {
        light,
        exposure: course.exposure,
        background: None,
    }
}

/// The lighting table of paint `variant` (variant k >= 1: table k - 1; variant 0 and a variant past the tables:
/// table 0, as the game keeps its default set).
fn paint_table(tables: &[Vec<LitMaterial>], variant: u32) -> Option<&Vec<LitMaterial>> {
    tables
        .get((variant as usize).saturating_sub(1))
        .or_else(|| tables.first())
}

/// GT2's car reflection's Schlick F0 (0.06 on the paint; its
/// 0.08 on the lamp lenses needs the light mask, which the pass's mask slot does not hold).
pub const GT2_REFLECTION_F0: f32 = 0.06;

/// Legacy's paint knee under GT2's sphere passes and the menus' cars (psx-host `scene_fx.rs` `PAINT_KNEE`): the
/// paint luma ramp over which it starts, the shoulder's start, its ceiling and the reflection's cut on bright paint.
pub const GT2_PAINT_KNEE: Knee = Knee {
    ramp: (0.50, 0.66),
    shoulder: 0.58,
    ceiling: 0.93,
    cut: 0.4,
};

/// GT3's and GT4's lit programs' exponent by a material's shininess: below 6 -> 4, below 12 -> 8, else 16.
pub fn gs_power_of(shininess: f32) -> f32 {
    if shininess < 6.0 {
        4.0
    } else if shininess < 12.0 {
        8.0
    } else {
        16.0
    }
}

/// GT3's and GT4's lit car materials (CARLIGHT2, legacy scene.wgsl 982-1044, BASE-B2): the specular model, with the
/// material's own lighting material when it names one in the paint's table (Ma, Md, Ms, Me, the exponent from the
/// shininess: legacy `Gt3Finish::fixed_rows`, gt4-ovol `car_fixed_materials`), else without terms. `lamp_me`: a
/// lamp material's emission (GT3's flags bit 0) shows only while braking.
fn gs_car_shade(material: &Material, cx: &ShadeCx<'_>, desc: &mut MaterialDesc, report: &mut Report, lamp_me: bool) {
    let Some(k) = material.gs.as_ref().and_then(|g| g.material) else {
        desc.shading = Some(Shading::specular());
        report.note("material car light: no lighting material (the light's terms alone)");
        return;
    };
    match cx
        .paint_lighting
        .and_then(|t| paint_table(t, cx.variant))
        .and_then(|t| t.get(usize::from(k)))
    {
        Some(l) => {
            let rgb = |v: [f32; 4]| [v[0], v[1], v[2]];
            let me = if lamp_me && l.lamp && !cx.braking {
                [0.0; 3]
            } else {
                rgb(l.emission)
            };
            desc.shading = Some(Shading::specular_terms(
                rgb(l.ambient),
                rgb(l.diffuse),
                rgb(l.specular),
                me,
                gs_power_of(l.shininess),
            ));
            report.note("material paint lighting: the lighting material's ambient, diffuse, specular and emission");
        }
        None => {
            desc.shading = Some(Shading::specular());
            report.note("material names a lighting material the record does not hold");
        }
    }
}

/// The light a course gives a car drawn on it (CARLIGHT2, legacy gt2-ovol `raw.rs` `env0_cars` and psx-host
/// `scene_fx.rs` `car_light_of_cars`): every car light that is on (GT3 / GT4 Env0 car lights 0..3), the first as
/// the light and up to three more, each with its diffuse (`colors[1]`) and specular (`colors[2]`) color, toward
/// as stored (normalized; a light with no direction gives its ambient only); the ambient is the lights' ambients
/// summed (`colors[0]`, signed as stored: night courses store small negative terms, the car model clamps the sum).
/// The floor [`crate::carlight::NIGHT_FLOOR`] when the summed ambient is under 0 or a level roof gets less than it
/// ([`car_roof`]). Every term divided by the course's `exposure` (GT4 divides its car lights by its frame
/// scale at load; the frame draws at that exposure). Legacy also adds Env0's global ambient (+0xEF0), which no
/// record holds. None when no car light with a direction is on.
pub fn course_light(l: &Lighting, exposure: Option<f32>) -> Option<Light> {
    let k = match exposure {
        Some(e) if e.is_finite() && e > 0.0 => 1.0 / e,
        _ => 1.0,
    };
    let rgb = |v: [f32; 4]| [v[0], v[1], v[2]];
    let mut ambient = [0.0f32; 3];
    let mut lights: Vec<DirLight> = Vec::new();
    for c in l.car_lights.iter().filter(|c| c.on) {
        for (a, b) in ambient.iter_mut().zip(rgb(c.colors[0])) {
            *a += b;
        }
        let t = c.toward;
        let n = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
        if n.is_finite() && n > 1e-3 && lights.len() < 4 {
            lights.push(DirLight {
                toward: t.map(|x| x / n),
                color: rgb(c.colors[1]),
                specular: rgb(c.colors[2]),
            });
        }
    }
    let first = *lights.first()?;
    let dark = ambient.iter().sum::<f32>() < 0.0;
    let roof = car_roof(ambient, &lights);
    let mut more = [None; 3];
    for (m, d) in more.iter_mut().zip(lights.iter().skip(1)) {
        *m = Some(*d);
    }
    let light = Light {
        toward: first.toward,
        color: first.color,
        ambient,
        specular: first.specular,
        more,
        floor: if dark || roof < crate::carlight::NIGHT_FLOOR {
            crate::carlight::NIGHT_FLOOR
        } else {
            0.0
        },
    };
    Some(light.scaled(k))
}

/// The light a level roof gets: the channels' mean of the ambient plus
/// each light's diffuse times the up part of its direction.
pub fn car_roof(ambient: [f32; 3], lights: &[DirLight]) -> f32 {
    let mut r = ambient;
    for d in lights {
        for (x, c) in r.iter_mut().zip(d.color) {
            *x += c * d.toward[1].max(0.0);
        }
    }
    (r[0] + r[1] + r[2]) / 3.0
}

#[cfg(test)]
mod tests;
