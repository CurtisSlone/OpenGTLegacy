//! The race's picture (draw side, G2, G3, G3b): the course and the car from OVol, seen by the classic chase camera
//! through GT2's lens, and a plain HUD line over it. It reads the draw snapshot's frame (blended between two ticks,
//! [`crate::snapshot`]), never the game.
//!
//! 
//! The body at level 0 for every car at every distance (RACELOD; GT2's pick under `GTL_CAR_LOD=game`),
//! each wheel as its own parts at its pose (GT2's wheel matrix, resident `80067000`), the race's tire size, the course's car light row, the brake
//! lamps. Every car's gloss is the shared coat (COAT): the course's sky probe and the live cube
//! drawn around the view's car, the same on every title's car (no GT2 sphere map, no GT3 / GT4 specular).
//!
//! The car's shadow is the one shared effect (CARSHADOW, [`draw::carshadow`]): a soft
//! contact shadow from the car's footprint on the road under each tire, and by day and at dusk its shape cast along
//! the course's sun. The titles' own shadows (GT2's shadow part, GT3 / GT4's contact shadow part, GT4's sheared
//! light-shadow hull) are no longer drawn in the race.
//!
//! The car's shade (S6 SHADEWIRE, [`draw::RoadShade`]): by day and at dusk the road's shade
//! under the four wheel contacts (every title's `Physics.road_shade`), eased over 0.2 s, dims the car's sun light, its
//! sun shadow and its sky light together by the course's law ([`draw::ShadeLaw`]); at night the car keeps the
//! physics' light row (a PS1 course's lamp rows).

use camera::{CarLook, HoodMount};
use engine_render::probe::{COAT_STRENGTH, cube_read};
use engine_render::{
    AlphaMode, BlendMode, Camera, DrawItem, LiveCube, Mat4, MaterialDesc, MaterialId, ReflectionEnv, Renderer, SkyProbe,
    TargetId, TextureId, VertexColorMode, mat4_mul,
};
use ovol::io::Ovol;
use draw::wheelfx::WheelFxDraw;
use draw::{
    CarBraking, CarLightRow, CarOptions, CarShadow, CourseGuide, CourseOptions, Decorator, DrawableCar, DrawableCourse,
    Footprint, LookOverrides, RaceCarLight, RoadShade, Scene, ShadeEase, ShadowPose, ShadowSun, ShadowTargets, Title,
};
use vehicle::seat::Seat;

use crate::race_mirror;
use crate::pad::players::PLAYERS;
use crate::snapshot::{CameraShot, CarShot, RaceKey, ViewFrame};

pub type Res<T> = Result<T, String>;

/// The classic render pose and camera are in the drawing's own space (checked against the installed course: the
/// car's render position sits on the course's road, y up), so a point goes over as is.
fn to_draw(p: [f64; 3]) -> [f32; 3] {
    p.map(|v| v as f32)
}

/// Column `j` of a 3 x 3 matrix.
fn column(m: &[[f64; 3]; 3], j: usize) -> [f64; 3] {
    [m[0][j], m[1][j], m[2][j]]
}

/// The OVol ID of a GT2 car from its packed code.
pub fn car_id(car: u32) -> Option<String> {
    ovol::models::records::codes::code_chars(car).map(|c| format!("gt2-{}", c.trim_end_matches('-')))
}

/// GT2's car draw decisions for one car in one view (ovl0 `800140A4` car_draw_prepare, resident `80067354`
/// car_draw; the real-unit forms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarPick {
    /// The body's level (None: past the last level, not drawn).
    pub level: Option<u8>,
    /// The wheels' detail: 0 full (16 sides), 1 (8), 2 (6); None: no wheels.
    pub wheels: Option<u8>,
    /// The car's shadow drawn (GT2's rule: at levels 0 and 1, and the ghost's; CARSHADOW: the shared shadow, both
    /// parts).
    pub shadow: bool,
}

/// GT2's picks: `own` is the view's own car (CarDrawInfo +0 = 1: level 0 forced and the measure read as 0); `dz`
/// the car's distance from the eye times the view's LOD zoom, meters (GT2's measure is `(4 dz)^2`); `max` the
/// levels' max distances (GT2's cars: 5, 15, 300); `light_row` 3 is the black ghost (no wheels, the shadow kept).
pub fn car_pick(own: bool, dz: f64, max: &[f64], light_row: u8) -> CarPick {
    let (level, m) = if own {
        (Some(0), 0.0)
    } else {
        (max.iter().position(|&k| dz < k).map(|k| k as u8), dz)
    };
    // measure < 576 / 2,304 / 9,216: 4 dz < 24 / 48 / 96
    let wheels = match level {
        Some(_) if light_row < 3 && m < 6.0 => Some(0),
        Some(_) if light_row < 3 && m < 12.0 => Some(1),
        Some(_) if light_row < 3 && m < 24.0 => Some(2),
        _ => None,
    };
    let shadow = level.is_some_and(|l| l < 2 || light_row == 3);
    CarPick { level, wheels, shadow }
}

/// The race's pick for a car: every car at level 0 with full wheels and its shadow, at any distance ([`car_pick`] as
/// for the view's own car; the ghost keeps no wheels); with `game_lod` ([`car_lod_game`]) GT2's picks by distance.
pub fn race_pick(own: bool, game_lod: bool, dz: f64, max: &[f64], light_row: u8) -> CarPick {
    car_pick(own || !game_lod, dz, max, light_row)
}

/// `GTL_CAR_LOD=game`: the other cars at GT2's level and wheel picks ([`car_pick`] by distance, the rule before
/// RACELOD); otherwise every car is drawn at level 0, its full detail, with full wheels at every distance
/// ("the graphic rendering should only be the highest level of LoD for every car";
/// `PSX_CAR_LOD=game`). Read once.
pub fn car_lod_game() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("GTL_CAR_LOD").is_ok_and(|x| x == "game"))
}

/// GT2's rotation from angles (resident `80081284`): `RotY(a) RotX'(b)
/// RotZ(c)`, row-major (`v' = m v`); radians.
pub fn rotation_from_angles(a: f64, b: f64, c: f64) -> M3 {
    let (sx, cx) = a.sin_cos();
    let (sy, cy) = b.sin_cos();
    let (sz, cz) = c.sin_cos();
    [
        [cx * cz - sx * sy * sz, -cx * sz - sx * sy * cz, sx * cy],
        [cy * sz, cy * cz, sy],
        [-sx * cz - cx * sy * sz, sx * sz - cx * sy * cz, cx * cy],
    ]
}

type M3 = [[f64; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// A wheel part's frame (the OVol's wheel meshes: x the axle, outward on the right wheel; y up; z along) to GT2's
/// wheel template's (x, y the wheel's plane, z the axle; content/titles/gt2 `view.rs` `wheel_pos`).
const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

const PART_TO_TEMPLATE: M3 = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];

/// Wheel `k`'s rotation in the car's frame, on the part's frame (resident `80067000` with ovl0 `800140A4`'s angles):
/// yaw = the steer -/+ a quarter turn (left / right), the right wheels a half turn more and mirrored (the
/// template's z negated after the product); camber -/+ the axle's; the spin.
pub fn wheel_rotation(p: &physics::WheelPose, k: usize) -> M3 {
    use std::f64::consts::{FRAC_PI_2, PI};
    let right = k & 1 == 1;
    let yaw = p.steer + if right { FRAC_PI_2 + PI } else { -FRAC_PI_2 };
    let camber = if right { p.camber } else { -p.camber };
    let mut r = rotation_from_angles(yaw, camber, p.spin);
    if right {
        for row in &mut r {
            row[2] = -row[2];
        }
    }
    mul(&r, &PART_TO_TEMPLATE)
}

/// A row-major rotation (columns: the local axes) and a place as a column-major matrix.
fn affine(m: &M3, t: [f64; 3]) -> Mat4 {
    [
        [m[0][0] as f32, m[1][0] as f32, m[2][0] as f32, 0.0],
        [m[0][1] as f32, m[1][1] as f32, m[2][1] as f32, 0.0],
        [m[0][2] as f32, m[1][2] as f32, m[2][2] as f32, 0.0],
        [t[0] as f32, t[1] as f32, t[2] as f32, 1.0],
    ]
}

/// What a car item is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// A body part, of a level (None: every level).
    Body(Option<u8>),
    Shadow,
    /// A wheel part: its wheel, its detail (the treads' level; None: the hub, drawn at every detail), its scale from
    /// the garage's tire to the race's (the part's frame).
    Wheel {
        wheel: usize,
        detail: Option<u8>,
        hub: bool,
    },
    /// An imported car's wheel part (CARFIX): its wheel, its level (None: every level), its place in the wheel's
    /// rest frame.
    Own {
        wheel: usize,
        level: Option<u8>,
        own: OwnPart,
    },
}

/// An imported wheel part in GT2's wheel frame at rest (`wheel_rotation` of a standing wheel): its linear part and
/// its offset from the wheel's center, and the record's tire radius (meters; 0: not known).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnPart {
    pub rel: M3,
    pub off: [f64; 3],
    pub radius: f64,
}

impl OwnPart {
    /// The scale from the record's tire to a race tire of radius `race`: their ratio within 0.7 to 1.4, else 1.
    pub fn scale(&self, race: f64) -> f64 {
        let q = race / self.radius;
        if q.is_finite() && (0.7..=1.4).contains(&q) {
            q
        } else {
            1.0
        }
    }
}

fn transpose(m: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| m[j][i]))
}

fn apply(m: &M3, v: [f64; 3]) -> [f64; 3] {
    core::array::from_fn(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
}

/// An item transform's linear part (row-major) and translation.
fn split(t: &Mat4) -> (M3, [f64; 3]) {
    (
        core::array::from_fn(|i| core::array::from_fn(|j| f64::from(t[j][i]))),
        core::array::from_fn(|i| f64::from(t[3][i])),
    )
}

/// The title of a car by its content ID's prefix.
pub fn car_title(id: &str) -> Option<Title> {
    match id.split('-').next() {
        Some("gt1") => Some(Title::Gt1),
        Some("gt2") => Some(Title::Gt2),
        Some("gt3") => Some(Title::Gt3),
        Some("gt4") => Some(Title::Gt4),
        _ => None,
    }
}

/// GT2's level distances (its cars' "max distance" 5, 15, 300 m) for a car whose levels say none (GT3 and GT4
/// records hold 0): the first levels at 5 and 15 m, the last at 300 m.
pub fn fallback_levels(n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| {
            if k + 1 == n {
                300.0
            } else {
                [5.0, 15.0, 300.0][k.min(2)]
            }
        })
        .collect()
}

/// Where an imported car's wheel parts are drawn (CARFIX): every part in GT2's wheel frame at rest, so it turns,
/// rolls, cambers and strokes as GT2's wheels do. A part's place relative to its wheel is the record's, taken into
/// the rest frame (`wheel_rotation` of a standing wheel, inverted); a left wheel placed with its right twin's own
/// linear part (GT3's records: translated only, the rim facing in) takes the twin's, as every title's wheel meshes
/// are built in the right wheel's frame.
fn own_parts(car: &DrawableCar) -> Vec<(usize, usize, Option<u8>, OwnPart)> {
    let items: Vec<Mat4> = car.base.items.iter().map(|it| it.transform).collect();
    own_parts_of(&car.parts, &car.wheels, &items)
}

/// [`own_parts`] from the parts, the wheels and each item's transform.
fn own_parts_of(
    parts: &[draw::Part],
    wheels: &[draw::Wheel],
    items: &[Mat4],
) -> Vec<(usize, usize, Option<u8>, OwnPart)> {
    let rest = |place: usize| wheel_rotation(&physics::WheelPose::default(), place);
    let lin_of = |pi: u32| {
        let k = parts.get(pi as usize)?.item?;
        Some(split(items.get(k)?))
    };
    let mut out = Vec::new();
    for w in wheels {
        let place = usize::from(w.place);
        if place >= 4 {
            continue;
        }
        let centre = w.centre.map(f64::from);
        let rec_r = w.radius_m.map(f64::from).unwrap_or_else(|| {
            w.parts
                .iter()
                .filter_map(|&pi| parts.get(pi as usize)?.bounds)
                .map(|(lo, hi)| f64::from(lo[1].abs().max(hi[1].abs())))
                .fold(0.0, f64::max)
        });
        let twin = wheels.iter().find(|t| usize::from(t.place) == place + 1);
        for (j, &pi) in w.parts.iter().enumerate() {
            let Some(part) = parts.get(pi as usize) else { continue };
            let Some(k) = part.item else { continue };
            let Some((l, o)) = lin_of(pi) else { continue };
            let mut base = (rest(place), l, o, centre);
            if place % 2 == 0
                && let Some(t) = twin
                && let Some(tp) = t.parts.get(j)
                && let Some((tl, to)) = lin_of(*tp)
                && (0..3).all(|a| (0..3).all(|b| (tl[a][b] - l[a][b]).abs() < 1e-4))
            {
                base = (rest(place + 1), tl, to, t.centre.map(f64::from));
            }
            let (r0, l, o, c) = base;
            let rt = transpose(&r0);
            let own = OwnPart {
                rel: mul(&rt, &l),
                off: apply(&rt, core::array::from_fn(|a| o[a] - c[a])),
                radius: rec_r,
            };
            out.push((k, place, part.level, own));
        }
    }
    out
}

/// An imported wheel part's transform in the car's frame for wheel pose `p` on wheel `k`, scaled by `scale`, its
/// wheel's center moved by `shift` (GT1's own places).
pub fn own_wheel_transform(p: &physics::WheelPose, k: usize, own: &OwnPart, scale: f64, shift: [f64; 3]) -> Mat4 {
    let r = wheel_rotation(p, k);
    let rs: M3 = core::array::from_fn(|i| core::array::from_fn(|j| r[i][j] * scale));
    let lin = mul(&rs, &own.rel);
    let d = apply(&rs, own.off);
    affine(&lin, core::array::from_fn(|a| p.place[a] + shift[a] + d[a]))
}

/// A tire as the OVol's wheel parts were built (the garage's) or as the race builds it (ovl0
/// `80017F2C` -> resident `80061218`), meters: the radius, the width, the hub's half size and the hub's plane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TireFit {
    pub radius: f64,
    pub width: f64,
    pub hub_half: f64,
    pub hub_plane: f64,
}

/// GT2's hub inset by the wheel's kind, 1/4096 m (`80091768`, four s16 of the executable's resident data; ovl0
/// `80017F2C` indexes it by the race entry's set-up word, `(word >> 7) & 6` as a byte offset, so the word's bits 8
/// and 9: the wheel's variant).
const HUB_INSET: [i64; 4] = [0, 81, 163, 245];

/// The inset GT2's resident `80061414` writes before a caller overwrites it (0x7A, 122 / 4096 m): used when the
/// drive has no set-up word (a license demo: its set-up is not in the installed record).
const DEFAULT_INSET: i64 = 0x7A;

/// The hub inset (1/4096 m) of a race car with set-up word `wheel` (ovl0 `80017F2C`).
pub fn hub_inset(wheel: Option<u32>) -> i64 {
    wheel.map_or(DEFAULT_INSET, |w| HUB_INSET[((w >> 8) & 3) as usize])
}

impl TireFit {
    /// The race's: radius car+0x410, width +0x418, the hub `(radius x (4096 - (sidewall << 12) / radius)) >> 12`,
    /// the plane `width / 2 - inset` ([`hub_inset`], 1/4096 m).
    pub fn race(t: &physics::TireSize, inset: i64) -> TireFit {
        let q = |m: f64| (m * 4096.0).round() as i64;
        let (r, w, s) = (q(t.radius), q(t.width), q(t.sidewall));
        let ratio = if r > 0 { 4096 - (s << 12) / r } else { 3072 };
        TireFit {
            radius: t.radius,
            width: t.width,
            hub_half: ((r * ratio) >> 12) as f64 / 4096.0,
            hub_plane: ((w >> 1) - inset) as f64 / 4096.0,
        }
    }

    /// The scale of a part built for `garage` to this tire, in the part's frame (x the axle).
    fn scale_from(&self, garage: &TireFit, hub: bool) -> [f64; 3] {
        let q = |a: f64, b: f64| if a > 0.0 && b > 0.0 { a / b } else { 1.0 };
        if hub {
            let s = q(self.hub_half, garage.hub_half);
            [q(self.hub_plane, garage.hub_plane), s, s]
        } else {
            let s = q(self.radius, garage.radius);
            [q(self.width, garage.width), s, s]
        }
    }
}

/// The garage tire of each axle from the wheel parts' meshes: a tread's width and radius (its x extent, its
/// largest |y|), the hub's plane and half size.
fn garage_tires(car: &DrawableCar, roles: &[Option<Role>]) -> [TireFit; 2] {
    let mut out = [TireFit::default(); 2];
    for p in &car.parts {
        let (Some(k), Some((lo, hi))) = (p.item, p.bounds) else {
            continue;
        };
        let Some(Some(Role::Wheel { wheel, detail, hub })) = roles.get(k).copied() else {
            continue;
        };
        let t = &mut out[(wheel / 2).min(1)];
        let ry = f64::from(lo[1].abs().max(hi[1].abs()));
        if hub {
            t.hub_half = ry;
            t.hub_plane = f64::from(hi[0].abs().max(lo[0].abs()));
        } else if detail == Some(0) && !p.name.contains("outside") {
            t.radius = ry;
            t.width = f64::from(hi[0] - lo[0]);
        }
    }
    out
}

/// The box of the body parts of the first level (and those of every level) as placed, in the car's frame (a seated
/// car's body moved by its seat): min and max, meters (min > max on an axis when no body part has bounds).
fn body_box(car: &DrawableCar, roles: &[Option<Role>], seat: Option<&Seat>) -> ([f64; 3], [f64; 3]) {
    let lift = seat.map_or([0.0; 3], |s| s.body);
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in &car.parts {
        let (Some(k), Some((a, b))) = (p.item, p.bounds) else {
            continue;
        };
        if !matches!(roles.get(k).copied().flatten(), Some(Role::Body(None | Some(0)))) {
            continue;
        }
        let Some(it) = car.base.items.get(k) else { continue };
        for n in 0..8 {
            let q = [
                if n & 1 == 0 { a[0] } else { b[0] },
                if n & 2 == 0 { a[1] } else { b[1] },
                if n & 4 == 0 { a[2] } else { b[2] },
            ];
            let w = engine_render::mat4_transform_point(&it.transform, q);
            for x in 0..3 {
                let v = f64::from(w[x]) + lift[x];
                lo[x] = lo[x].min(v);
                hi[x] = hi[x].max(v);
            }
        }
    }
    (lo, hi)
}

/// The car's footprint for the shared shadow (CARSHADOW), in the car's frame: the box of the body parts of the first
/// level (and those of every level) as placed (a seated car's body moved by its seat), and the wheels' centers (x, z)
/// as the record places them (a seated car's moved by its seat), in GT2's wheel order.
fn footprint(car: &DrawableCar, roles: &[Option<Role>], seat: Option<&Seat>) -> Option<Footprint> {
    let (lo, hi) = body_box(car, roles, seat);
    let mut wheels = [[0.0f32; 2]; 4];
    let mut seen = [false; 4];
    for w in &car.wheels {
        let k = usize::from(w.place);
        if k < 4 {
            let shift = seat.map_or([0.0; 3], |s| s.wheel[k]);
            wheels[k] = [
                (f64::from(w.centre[0]) + shift[0]) as f32,
                (f64::from(w.centre[2]) + shift[2]) as f32,
            ];
            seen[k] = true;
        }
    }
    Footprint::new(
        lo.map(|v| v as f32),
        hi.map(|v| v as f32),
        seen.iter().all(|s| *s).then_some(wheels),
    )
}

/// `GTL_CAR_SHADOW` (a measuring aid, not a setting): `off` draws no car shadow, `contact` the contact shadow alone;
/// otherwise both (CARSHADOW). Read once.
fn car_shadow_parts() -> (bool, bool) {
    static V: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    *V.get_or_init(|| match std::env::var("GTL_CAR_SHADOW").as_deref() {
        Ok("off") => (false, false),
        Ok("contact") => (true, false),
        _ => (true, true),
    })
}

/// The race's drawables, loaded on the first picture of a race.
pub struct RaceDraw {
    key: RaceKey,
    course: DrawableCourse,
    car: Option<RaceCar>,
    /// G6: the field's other cars (each distinct car and paint loaded once) and, by car index from 1, which of them
    /// draws it (None: drawn as the player's car).
    field_cars: Vec<RaceCar>,
    field_of: Vec<Option<usize>>,
    pub problems: Vec<String>,
    /// The course's sky probe (COAT; None: no sky items, or it could not be made) and how long it took (ms: the
    /// dome read with the course, the probe built here).
    probe: Option<SkyProbe>,
    probe_ms: Option<(f32, f32)>,
    /// Each player's view's picture (split screen has several; one player the first alone).
    views: [ViewDraw; PLAYERS],
    /// Which of them is being drawn.
    at: usize,
    /// What the last picture's car draw picked (the headless log).
    pub last: Option<String>,
    /// The sun shadows' mask and targets (made at the first picture with a sun shadow).
    shadows: Option<ShadowTargets>,
    /// The sun shadows of this frame by car: the same in every player's view, so drawn for the first that shows them.
    suns: Vec<(usize, draw::carshadow::SunDraw)>,
    /// How many views the picture is high (2 in split screen).
    rows: u32,
    /// The course's road shade (None: the record gives none, every car in the open).
    road: Option<RoadShade>,
    /// Each car's shade pair, eased.
    ease: Vec<ShadeEase>,
    /// The measuring aid `GTL_SHADE_SPOT` (None: off).
    spot: Option<SpotAid>,
    /// The wheels' smoke and dust sprites (WHEELFX; None: they could not be made, the race draws without them).
    fx: Option<WheelFxDraw>,
    /// The rear-view mirror's target (MIRROR; made at the first picture that shows it).
    mirror: Option<race_mirror::MirrorTarget>,
    /// The mirror could not be drawn (said once in the log; the race draws without it).
    mirror_failed: bool,
    /// The ghost's two materials (GHOST; None: they could not be made, the race draws without a ghost).
    ghost: Option<GhostLook>,
    /// Targets of an earlier race, used again (a renderer's targets are never dropped).
    spare: SpareTargets,
}

/// GHOST: how much of the shared coat the ghost's sheen takes (times the coat's strength on a clean car). 1: the
/// sheen a clean car of this shape would carry, with no car under it. (2 was tried: the roof and trunk went to
/// plain white under a bright sky and hid the road behind them.)
pub const GHOST_SHEEN: f32 = 1.0;

/// GHOST: the ghost's see-through look, as GT2 draws its ghost (ovl0 `800140A4` for a car of driver kind 1):
/// the body's texels are not drawn, only its reflection layer is added over the picture, and it has
/// no wheels. Here the body is drawn twice with these materials in place of its own: `depth` adds nothing and
/// writes depth, so only the ghost's nearest faces take the sheen and walls in front of it hide it; `sheen` adds
/// the shared coat (COAT: the sky probe and the live cube) on black, one draw layer nearer.
#[derive(Clone, Copy)]
struct GhostLook {
    depth: MaterialId,
    sheen: MaterialId,
}

impl GhostLook {
    fn new(r: &mut dyn Renderer) -> Res<GhostLook> {
        let black = MaterialDesc {
            base_color: [0.0, 0.0, 0.0, 1.0],
            alpha: AlphaMode::Blend {
                mode: BlendMode::Add,
                stp: false,
            },
            vertex_color: VertexColorMode::Ignore,
            lit: false,
            ..MaterialDesc::default()
        };
        let depth = r
            .create_material(&MaterialDesc {
                depth_write: Some(true),
                ..black
            })
            .map_err(|e| format!("ghost look: {e}"))?;
        let sheen = r
            .create_material(&MaterialDesc {
                depth_write: Some(false),
                layer: 1,
                ..black
            })
            .map_err(|e| format!("ghost look: {e}"))?;
        Ok(GhostLook { depth, sheen })
    }

    /// The two draws of one of the ghost's body items.
    fn draws(&self, it: &DrawItem) -> [DrawItem; 2] {
        let plain = DrawItem {
            tint: [1.0; 4],
            light_row: None,
            lamp: 0.0,
            highlight: false,
            ..*it
        };
        [
            DrawItem {
                material: Some(self.depth),
                coat: 0.0,
                ..plain
            },
            DrawItem {
                material: Some(self.sheen),
                ..plain
            },
        ]
    }
}

/// What one player's view keeps between its pictures.
#[derive(Default)]
struct ViewDraw {
    /// The picture's target and its texture (made at the first picture, again when the size changes).
    target: Option<(TargetId, TextureId, u32, u32)>,
    /// A picture was drawn (before the first, every live cube face is).
    drawn: bool,
    /// HITCH: which course items the last picture drew (door not 0), for the shown / hidden counts.
    shown: Vec<bool>,
}

/// The picture targets a race leaves for the next one.
#[derive(Clone, Debug, Default)]
pub struct SpareTargets {
    pictures: Vec<TargetId>,
    mirror: Option<TargetId>,
    shadows: Vec<TargetId>,
}

/// `GTL_WHEEL_FX=off` (a measuring aid, not a setting): no smoke or dust drawn (the pool still steps on the tick).
fn wheel_fx_on() -> bool {
    std::env::var("GTL_WHEEL_FX").map_or(true, |v| v != "off")
}

/// `GTL_CAR_SHADE` (a measuring aid, not a setting): `off` draws every car as before S6 (no road shade; the physics'
/// light row on GT1 / GT2 courses by day too).
fn car_shade_on() -> bool {
    std::env::var("GTL_CAR_SHADE").map_or(true, |v| v != "off")
}

/// SHADEWIRE (measurement only; off unless `GTL_SHADE_SPOT` is set, `D1:D2:..` in meters along the route): each
/// picture moves the view (the cars and the camera, turned together) to the next distance in the list, on the road
/// at the route there, so a shade spot can be shot without driving to it. The game and its state are not touched.
struct SpotAid {
    guide: CourseGuide,
    spots: Vec<f64>,
    next: usize,
}

impl SpotAid {
    fn load(o: &Ovol, id: &str) -> Option<SpotAid> {
        let v = std::env::var("GTL_SHADE_SPOT").ok()?;
        let spots: Vec<f64> = v.split(':').filter_map(|x| x.trim().parse().ok()).collect();
        if spots.is_empty() {
            return None;
        }
        let guide = CourseGuide::from_course(o, id).ok()?;
        Some(SpotAid { guide, spots, next: 0 })
    }

    /// `v` moved to the next spot (None: the route has no place there). `frame`: the record's frame in the race's.
    fn view(&mut self, v: &ViewFrame, frame: Option<Mat4>) -> Option<ViewFrame> {
        let d = self.spots[self.next % self.spots.len()];
        self.next += 1;
        let (p, fwd) = self.guide.route_at(d)?;
        let y = self.guide.height_near(p[0], p[2], Some(p[1])).unwrap_or(p[1]);
        let (s, t) = match frame {
            Some(f) if f[0][0].is_normal() => (f64::from(f[0][0]), [0, 1, 2].map(|a| f64::from(f[3][a]))),
            _ => (1.0, [0.0; 3]),
        };
        let road = [0, 1, 2].map(|a| f64::from([p[0], y, p[2]][a]) * s + t[a]);
        let c0 = v.cars.first()?;
        let ride = c0.pose.position[1] - c0.look.shadow_position[1];
        let old = c0.pose.position;
        let new = [road[0], road[1] + ride, road[2]];
        // the turn about y taking the car's forward (-z) onto the route's
        let m = &c0.pose.rotation;
        let (fx, fz) = (-m[0][2], -m[2][2]);
        let turn = f64::from(fwd[2]).atan2(f64::from(fwd[0])) - fz.atan2(fx);
        let (sn, cs) = turn.sin_cos();
        let ry = |q: [f64; 3]| [cs * q[0] - sn * q[2], q[1], sn * q[0] + cs * q[2]];
        let place = |q: [f64; 3]| {
            let r = ry([q[0] - old[0], q[1] - old[1], q[2] - old[2]]);
            [r[0] + new[0], r[1] + new[1], r[2] + new[2]]
        };
        let rot = |m: &[[f64; 3]; 3]| -> [[f64; 3]; 3] {
            let cols: [[f64; 3]; 3] = core::array::from_fn(|j| ry([m[0][j], m[1][j], m[2][j]]));
            core::array::from_fn(|i| core::array::from_fn(|j| cols[j][i]))
        };
        let mut out = v.clone();
        for c in &mut out.cars {
            c.pose.position = place(c.pose.position);
            c.pose.rotation = rot(&c.pose.rotation);
            c.look.shadow_position = place(c.look.shadow_position);
            c.look.shadow_rotation = rot(&c.look.shadow_rotation);
        }
        out.camera.eye = place(out.camera.eye);
        out.camera.axes = rot(&out.camera.axes);
        Some(out)
    }
}

/// The race's car: the drawable (every level built), each item's role, the course's light rows and reflection map,
/// the car light, and for an imported car its seat on GT2's wheels.
struct RaceCar {
    car: DrawableCar,
    roles: Vec<Option<Role>>,
    garage: [TireFit; 2],
    /// The race's hub inset, 1/4096 m ([`hub_inset`]).
    inset: i64,
    /// The levels' max distances (GT2's rule 1: the raw value; else the meters, or none; GT2's 5 / 15 / 300 m where
    /// the record says 0 everywhere).
    max: Vec<f64>,
    rows: [Option<CarLightRow>; 3],
    /// Per item: left out of the shared coat (wheels, tires, the shadow, the interior: [`coat_skipped`]).
    no_coat: Vec<bool>,
    /// The course's car light (None: it could not be read; the frame keeps the course's).
    light: Option<RaceCarLight>,
    /// A PS1 car (GT1, GT2): kept off the course's exposure; lit by the course's sky light on every course by day
    /// and at dusk (SKYLIGHT), on GT3 and GT4 courses at night too; on GT1 and GT2 night courses unlit, its rows.
    ps1: bool,
    seat: Option<Seat>,
    /// The shared car shadow (CARSHADOW; None: the car has no body box to make one from).
    shadow: Option<CarShadow>,
    /// The hood view's mount (HOODCAM; None: the car has no body box: the view stays GT2's in-car eye).
    hood: Option<HoodMount>,
}

impl RaceCar {
    #[allow(clippy::too_many_arguments)]
    fn load(
        r: &mut dyn Renderer,
        o: &Ovol,
        course: &Ovol,
        id: &str,
        course_id: &str,
        painted: Option<[f32; 3]>,
        seat: Option<Seat>,
        variant: u32,
        wheel: Option<u32>,
        problems: &mut Vec<String>,
    ) -> Res<RaceCar> {
        // (an install from before the wheels' pictures: the car's own)
        let hub = wheel.and_then(|w| {
            draw::wheels::hub_of(o, w)
                .unwrap_or_else(|e| {
                    problems.push(format!("{id}: its own wheels are drawn: {e}"));
                    None
                })
        });
        let title = car_title(id);
        let gt2 = title == Some(Title::Gt2);
        let light = match RaceCarLight::from_course(course, course_id, painted) {
            // the course's shadow color only drew GT4's sheared hull: the race draws the shared shadow instead
            Ok(l) => Some(RaceCarLight { shadow: None, ..l }),
            Err(e) => {
                problems.push(format!("{course_id}: car light: {e}"));
                None
            }
        };
        let time = light.map(|l| l.time);
        let ps1 = matches!(title, Some(Title::Gt1 | Title::Gt2));
        // a PS1 car is lit by the course's sky light (SKYLIGHT; GT1 and GT2 night courses: unlit, their own rows)
        let ps1_lit = ps1 && light.is_some_and(|l| l.lights_ps1());
        let opts = CarOptions {
            every_level: true,
            variant,
            hub,
            night: time.is_some_and(|t| draw::night_set(title, t)),
            overrides: LookOverrides {
                lit: ps1_lit.then_some(true),
                ..LookOverrides::default()
            },
            ..CarOptions::default()
        };
        let car = draw::load_car(r, o, id, &opts).map_err(|e| format!("{id}: {e}"))?;
        let mut roles = vec![None; car.base.items.len()];
        if !gt2 {
            for (k, wheel, level, own) in own_parts(&car) {
                roles[k] = Some(Role::Own { wheel, level, own });
            }
        }
        for p in &car.parts {
            let Some(k) = p.item else { continue };
            if roles[k].is_some() {
                continue;
            }
            let Some(it) = car.base.items.get(k) else { continue };
            let at = [it.transform[3][0], it.transform[3][1], it.transform[3][2]];
            let wheel = car
                .wheels
                .iter()
                .position(|w| (0..3).all(|a| (w.centre[a] - at[a]).abs() < 1e-3));
            roles[k] = Some(match wheel {
                Some(w) if gt2 && (p.name.contains("tread") || p.name == "hub") => Role::Wheel {
                    wheel: usize::from(car.wheels[w].place).min(3),
                    detail: p.level,
                    hub: p.name == "hub",
                },
                // the title's own shadow part (GT1 / GT2's block, GT3 / GT4's contact shadow): kept to be left out
                _ if p.name == "shadow" => Role::Shadow,
                _ => Role::Body(p.level),
            });
        }
        let garage = garage_tires(&car, &roles);
        let hood = {
            let (lo, hi) = body_box(&car, &roles, seat.as_ref());
            HoodMount::new(lo, hi)
        };
        if hood.is_none() {
            problems.push(format!("{id}: hood view: no body box"));
        }
        let shadow = match footprint(&car, &roles, seat.as_ref()) {
            Some(f) => match CarShadow::new(r, f) {
                Ok(s) => Some(s),
                Err(e) => {
                    problems.push(format!("{id}: car shadow: {e}"));
                    None
                }
            },
            None => {
                problems.push(format!("{id}: car shadow: no body box"));
                None
            }
        };
        let mut max: Vec<f64> = car
            .levels
            .iter()
            .map(|l| match (l.rule, l.distance_m) {
                (1, _) => l.raw as f64,
                (_, Some(d)) => f64::from(d),
                _ => f64::INFINITY,
            })
            .collect();
        if !max.is_empty() && max.iter().all(|&m| m <= 0.0) {
            max = fallback_levels(max.len());
        }
        // rows: a lit PS1 car takes the shade levels as black shares (its level is in its light; SKYLIGHT), a GS car
        // none (its light takes the level); an unlit PS1 car (GT1 and GT2 night courses) the course's own
        let d4 = light.and_then(|l| l.ps1_rows());
        let rows = core::array::from_fn(|k| match (d4, ps1) {
            (Some(d), true) => Some(CarLightRow { row: d[k] }),
            (Some(_), false) => None,
            (None, _) => match CarLightRow::from_course(course, course_id, k) {
                Ok(x) => Some(x),
                Err(e) => {
                    problems.push(format!("{course_id}: car light row {k}: {e}"));
                    None
                }
            },
        });
        // the shared coat on every part but the wheels, tires, shadow and interior (COAT)
        let no_coat = (0..car.base.items.len())
            .map(|k| {
                matches!(roles[k], Some(Role::Wheel { .. } | Role::Own { .. } | Role::Shadow))
                    || car.parts.iter().any(|p| p.item == Some(k) && coat_skipped(&p.name))
            })
            .collect();
        Ok(RaceCar {
            car,
            roles,
            garage,
            inset: DEFAULT_INSET,
            max,
            rows,
            no_coat,
            light,
            ps1,
            seat,
            shadow,
            hood,
        })
    }

    /// Where car `c` is for its shadow: its frame (the footprint's) and each tire's contact with the road (the wheel's
    /// center a race tire's radius down the car's up axis).
    fn shadow_pose(&self, c: &CarShot) -> ShadowPose {
        let body = RaceDraw::car_transform(c);
        let contacts = core::array::from_fn(|k| {
            let Some(p) = c.wheels.get(k) else {
                return engine_render::mat4_transform_point(&body, [0.0; 3]);
            };
            let shift = self.seat.as_ref().map_or([0.0; 3], |s| s.wheel[k]);
            let r = c.look.tires[(k / 2).min(1)].radius;
            let r = if r.is_finite() && r > 0.05 { r } else { 0.3 };
            let local: [f32; 3] =
                core::array::from_fn(|a| (p.place[a] + shift[a] - if a == 1 { r } else { 0.0 }) as f32);
            engine_render::mat4_transform_point(&body, local)
        });
        ShadowPose { body, contacts }
    }

    /// The car's items as GT2 draws them in this view (`k` the car's index), decorated; and what was picked.
    /// `light`: the car's light this frame (its row and shade set), `row` its palette row, `cube` the live cube's
    /// center (COAT; None: not drawn).
    #[allow(clippy::too_many_arguments)]
    fn scene(
        &self,
        c: &CarShot,
        k: usize,
        cam: &CameraShot,
        camera: Camera,
        light: Option<RaceCarLight>,
        row: u8,
        cube: Option<[f32; 3]>,
        mirror: bool,
        ghost: bool,
    ) -> (Scene, CarPick) {
        let body = RaceDraw::car_transform(c);
        let d = (0..3)
            .map(|a| (c.pose.position[a] - cam.eye[a]).powi(2))
            .sum::<f64>()
            .sqrt();
        // MIRROR: the mirror draws every car at full detail like the main view ("full
        // detail"), with no shadow; GT2's forced level 2 ([`race_mirror::pick`]) only under `GTL_CAR_LOD=game`
        // GHOST: the see-through ghost is GT2's light row 3 to the picks: no wheels, its shadow kept
        let pick_row = if ghost { 3 } else { c.look.light_row };
        let pick = if mirror {
            if car_lod_game() {
                race_mirror::pick(d * cam.lod_zoom, self.max.len(), pick_row)
            } else {
                CarPick {
                    shadow: false,
                    ..car_pick(true, d * cam.lod_zoom, &self.max, pick_row)
                }
            }
        } else {
            race_pick(
                k == usize::from(cam.mode.target),
                car_lod_game(),
                d * cam.lod_zoom,
                &self.max,
                pick_row,
            )
        };
        let race: [TireFit; 2] = core::array::from_fn(|a| TireFit::race(&c.look.tires[a], self.inset));
        let seated = match &self.seat {
            Some(s) => mat4_mul(&body, &affine(&IDENTITY, s.body)),
            None => body,
        };
        let posed = self.car.base.posed(|i| {
            let own = self.car.base.items[i].transform;
            // GHOST: only the items the coat goes on (the body: no wheels, tires, interior)
            if ghost && self.no_coat.get(i).copied().unwrap_or(false) {
                return None;
            }
            match self.roles.get(i).copied().flatten()? {
                Role::Body(l) => {
                    (pick.level.is_some() && (l.is_none() || l == pick.level)).then(|| mat4_mul(&seated, &own))
                }
                Role::Own { wheel, level, own } => {
                    pick.wheels?;
                    if pick.level.is_none() || (level.is_some() && level != pick.level) {
                        return None;
                    }
                    let p = c.wheels.get(wheel)?;
                    let shift = self.seat.as_ref().map_or([0.0; 3], |s| s.wheel[wheel]);
                    let scale = own.scale(race[(wheel / 2).min(1)].radius);
                    Some(mat4_mul(&body, &own_wheel_transform(p, wheel, &own, scale, shift)))
                }
                // the title's own shadow: not drawn (CARSHADOW draws the shared one)
                Role::Shadow => None,
                Role::Wheel { wheel, detail, hub } => {
                    let dw = pick.wheels?;
                    if !hub && detail != Some(dw) {
                        return None;
                    }
                    let p = c.wheels.get(wheel)?;
                    let a = (wheel / 2).min(1);
                    let s = race[a].scale_from(&self.garage[a], hub);
                    let r = wheel_rotation(p, wheel);
                    let rs: M3 = core::array::from_fn(|i| core::array::from_fn(|j| r[i][j] * s[j]));
                    // the part's own offset from its wheel's center (none in GT2's records) kept, its mirror not
                    let w = &self.car.wheels[wheel];
                    let off: [f64; 3] = core::array::from_fn(|a| f64::from(own[3][a] - w.centre[a]));
                    let t: [f64; 3] =
                        core::array::from_fn(|a| p.place[a] + (0..3).map(|j| rs[a][j] * off[j]).sum::<f64>());
                    Some(mat4_mul(&body, &affine(&rs, t)))
                }
            }
        });
        // the shared coat (COAT): GT2's reflection fade (the car's shine) on every title's car; the live cube read by
        // the cars near its center
        let mut posed = posed;
        // no coat in the mirror (GT2's mirror cars have no reflection layer; the pass stays cheap)
        let strength = if ghost {
            // the ghost's sheen, in the mirror too (it is all there is of the ghost)
            COAT_STRENGTH * GHOST_SHEEN * coat_open(light.as_ref())
        } else if mirror {
            0.0
        } else {
            COAT_STRENGTH * (c.look.shine as f32).clamp(0.0, 1.0) * coat_open(light.as_ref())
        };
        let share = cube.map_or(0.0, |p| {
            let d: f32 = (0..3)
                .map(|a| (c.pose.position[a] as f32 - p[a]).powi(2))
                .sum::<f32>()
                .sqrt();
            cube_read(d)
        });
        for (k, it) in posed.items.iter_mut().enumerate() {
            if !self.no_coat.get(k).copied().unwrap_or(false) {
                it.coat = strength;
                it.coat_cube = share;
            }
        }
        let row = self.rows.get(usize::from(row)).copied().flatten();
        let mut ds: Vec<&dyn Decorator> = Vec::new();
        if let Some(row) = row.as_ref() {
            ds.push(row);
        }
        if c.look.braking {
            ds.push(&CarBraking);
        }
        if let Some(l) = light.as_ref() {
            ds.push(l);
        }
        let mut scene = Scene::decorated(&posed, camera, &ds);
        // every car through the one highlight limit (SKYLIGHT S2)
        scene.limit_highlights();
        // a PS1 car's texels as stored: not scaled by a GT4 course's exposure (CARFIX); on a GT3 or GT4 course lit
        // by the course's light in those units (RENDERFIX)
        if self.ps1
            && let Some(l) = &light
        {
            scene.scale_tint(l.ps1_tint());
            if let Some(p) = l.ps1_light() {
                scene.light = p;
            }
        }
        (scene, pick)
    }
}

/// The model car `k` of `raced` cars has of its own (`of`: per rival its place in `cars`; None: it draws with the
/// player's).
fn field_model<'a, T>(of: &[Option<usize>], cars: &'a [T], k: usize, raced: usize) -> Option<&'a T> {
    let j = k.checked_sub(1).filter(|_| k < raced)?;
    cars.get((*of.get(j)?)?)
}

/// A car this far ahead of the mirror's eye, meters, has no part in the mirror (longer than half of any car).
const MIRROR_CAR_M: f64 = 5.0;

/// A point of the race's frame in the record's frame of an imported course drawn with `frame` (a scale and a move,
/// no turn: [`course::present::DrawFrame::record_to_physics`]); the point as is when the scale is not a usable number.
fn record_point(frame: &Mat4, p: [f32; 3]) -> [f32; 3] {
    let s = frame[0][0];
    if !s.is_normal() {
        return p;
    }
    std::array::from_fn(|a| (p[a] - frame[3][a]) / s)
}

impl RaceDraw {
    /// The course and car of race `s` on `r` (the car may be missing: the course still draws).
    pub fn load(r: &mut dyn Renderer, s: &RaceKey) -> Res<RaceDraw> {
        let d = &s.draw;
        let all = draw::loadtime::Phase::start();
        let ph = draw::loadtime::Phase::start();
        let o = Ovol::shared(&d.course_root).map_err(|e| format!("{}: {e}", d.course_root.display()))?;
        ph.done("draw: OVol open (course root)");
        let course_id = d.course_id.clone();
        let ph = draw::loadtime::Phase::start();
        let course = draw::load_course(
            r,
            &o,
            &course_id,
            &CourseOptions {
                resident: true,
                // GT4's visibility lists: their cells are in the record's frame; `render` looks them up with the
                // eye taken back into it (FARLISTS: an imported course's far copies were never drawn)
                lists: true,
                ..Default::default()
            },
        )
        .map_err(|e| format!("{course_id}: {e}"))?;
        ph.done("draw: course (all)");
        let ph = draw::loadtime::Phase::start();
        let mut problems = Vec::new();
        let car = match &d.car_id {
            Some(id) => {
                let co = if d.car_root == d.course_root {
                    Ok(None)
                } else {
                    Ovol::shared(&d.car_root).map(Some)
                };
                match co {
                    Ok(co) => {
                        // the course's light rows and reflection map are read from the course's root: a car from
                        // another root is loaded from its own and lit by the course's
                        let from = co.as_deref().unwrap_or(&o);
                        match RaceCar::load(
                            r,
                            from,
                            &o,
                            id,
                            &course_id,
                            course.look.sun,
                            d.seat,
                            menu::paint::variant(from, id, d.paint),
                            d.wheel,
                            &mut problems,
                        ) {
                            Ok(c) => Some(RaceCar {
                                inset: hub_inset(d.wheel),
                                ..c
                            }),
                            Err(e) => {
                                problems.push(e);
                                None
                            }
                        }
                    }
                    Err(e) => {
                        problems.push(format!("{}: {e}", d.car_root.display()));
                        None
                    }
                }
            }
            None => None,
        };
        ph.done("draw: car (record, parts, wheels, textures)");
        // G6: the field, each car from its own root, each car and paint once
        let ph = draw::loadtime::Phase::start();
        let mut field_cars: Vec<RaceCar> = Vec::new();
        let mut loaded: Vec<(&crate::race::FieldCar, Option<usize>)> = Vec::new();
        let mut field_of = Vec::new();
        for f in &d.field {
            let crate::race::FieldCar { id, variant, root, seat, wheel, .. } = f;
            if id.is_empty() {
                field_of.push(None);
                continue;
            }
            if let Some((_, k)) = loaded.iter().find(|(x, _)| (&x.id, x.variant, x.wheel) == (id, *variant, *wheel)) {
                field_of.push(*k);
                continue;
            }
            let from = Ovol::shared(root).map_err(|e| format!("{}: {e}", root.display()));
            let car = from.and_then(|from| {
                RaceCar::load(r, &from, &o, id, &course_id, course.look.sun, *seat, *variant, *wheel, &mut problems)
            });
            let k = match car {
                Ok(c) => {
                    field_cars.push(RaceCar { inset: hub_inset(*wheel), ..c });
                    Some(field_cars.len() - 1)
                }
                Err(e) => {
                    problems.push(format!("field car {id}: {e}"));
                    None
                }
            };
            loaded.push((f, k));
            field_of.push(k);
        }
        if !d.field.is_empty() {
            ph.done("draw: field cars");
        }
        // S6: the road's shade for the cars (an install before the shade data gives none: the cars in the open)
        let road = match RoadShade::from_course(&o, &course_id) {
            Ok(r) => r,
            Err(e) => {
                problems.push(format!("{course_id}: road shade: {e}"));
                None
            }
        };
        let spot = SpotAid::load(&o, &course_id);
        // the course's sky probe (COAT): the painted sky read with the course, the sun of the cars' light
        let (mut probe, mut probe_ms) = (None, None);
        if let Some(dome) = &course.look.dome {
            let sun = car.as_ref().and_then(|c| c.light).map(|l| l.sky);
            let p = draw::SkyProbe::build(dome, sun.as_ref().and_then(|s| s.shining()));
            match r.create_texture(&p.image, false) {
                Ok(t) => {
                    probe = Some(SkyProbe {
                        texture: t,
                        size: p.size,
                    });
                    probe_ms = Some((dome.ms, p.ms));
                }
                Err(e) => problems.push(format!("{course_id}: sky probe: {e}")),
            }
        }
        let fx = if wheel_fx_on() {
            match WheelFxDraw::new(r) {
                Ok(f) => Some(f),
                Err(e) => {
                    problems.push(format!("wheel effects: {e}"));
                    None
                }
            }
        } else {
            None
        };
        let ghost = match GhostLook::new(r) {
            Ok(g) => Some(g),
            Err(e) => {
                problems.push(e);
                None
            }
        };
        all.done("draw: race picture load (total)");
        Ok(RaceDraw {
            key: s.clone(),
            course,
            car,
            field_cars,
            field_of,
            problems,
            probe,
            probe_ms,
            views: Default::default(),
            at: 0,
            last: None,
            shadows: None,
            suns: Vec::new(),
            rows: 1,
            road,
            ease: Vec::new(),
            spot,
            fx,
            mirror: None,
            mirror_failed: false,
            ghost,
            spare: SpareTargets::default(),
        })
    }

    /// Uses `spare`, an earlier race's targets, before it makes its own.
    pub fn reuse(&mut self, spare: SpareTargets) {
        self.spare = spare;
    }

    /// The race is over: its targets, for the next one.
    pub fn into_targets(self) -> SpareTargets {
        let mut s = self.spare;
        s.pictures.extend(self.views.iter().filter_map(|v| v.target).map(|t| t.0));
        s.mirror = self.mirror.map(|m| m.target).or(s.mirror);
        if let Some(t) = self.shadows {
            s.shadows.extend(t.into_targets());
        }
        s
    }

    /// The car's drawing facts (the load log): the garage tires its wheel parts were built with, the wheels'
    /// centers there, the levels' max distances.
    pub fn summary(&self) -> Option<String> {
        let c = self.car.as_ref()?;
        let t = |f: &TireFit| {
            format!(
                "r {:.4} w {:.4} hub {:.4} plane {:.4}",
                f.radius, f.width, f.hub_half, f.hub_plane
            )
        };
        let centres: Vec<String> = c
            .car
            .wheels
            .iter()
            .map(|w| format!("({:.4}, {:.4}, {:.4})", w.centre[0], w.centre[1], w.centre[2]))
            .collect();
        let hood = match &c.hood {
            Some(h) => format!(
                "hood box ({:.3}, {:.3}, {:.3}) to ({:.3}, {:.3}, {:.3})",
                h.lo[0], h.lo[1], h.lo[2], h.hi[0], h.hi[1], h.hi[2]
            ),
            None => "hood box: none".to_string(),
        };
        let probe = match self.probe_ms {
            Some((d, b)) => format!("sky probe: dome {d:.1} ms, probe {b:.1} ms"),
            None => "sky probe: none".to_string(),
        };
        Some(format!(
            "car parts: {} items, {} wheel parts, {} without the coat; garage tires front {}, rear {}; garage wheel centers {}; level max {:?}; race hub inset {}; {hood}; {probe}",
            c.car.base.items.len(),
            c.roles.iter().filter(|r| matches!(r, Some(Role::Wheel { .. }))).count(),
            c.no_coat.iter().filter(|x| **x).count(),
            t(&c.garage[0]),
            t(&c.garage[1]),
            centres.join(" "),
            c.max,
            c.inset
        ))
    }

    /// Whether these drawables are race `s`'s.
    pub fn is_for(&self, s: &RaceKey) -> bool {
        self.key == *s
    }

    /// A view's camera as the renderer's camera: GT2's lens (the screen's center off the axis, x wider than y).
    pub fn camera(c: &CameraShot) -> Camera {
        let eye = to_draw(c.eye);
        // the axes' columns: x right, y up, z back
        let (up, back) = (column(&c.axes, 1), column(&c.axes, 2));
        Camera {
            eye,
            target: [
                eye[0] - back[0] as f32,
                eye[1] - back[1] as f32,
                eye[2] - back[2] as f32,
            ],
            up: to_draw(up),
            fov_y: c.fov_y as f32,
            near: 0.1,
            center: [c.shift.0 as f32, -c.shift.1 as f32],
            x_scale: c.x_scale as f32,
        }
    }

    /// HOODCAM: `v` with its camera moved to the hood view of the watched car (None: not the hood view, or the car
    /// has no mount).
    fn hood_view(&self, v: &ViewFrame) -> Option<ViewFrame> {
        if !v.camera.mode.hood {
            return None;
        }
        let target = usize::from(v.camera.mode.target);
        let mount = self.model_of(target)?.hood.as_ref()?;
        let car = v.cars.get(target)?;
        let mut out = v.clone();
        out.camera = v.camera.hood(car.pose.position, &car.pose.rotation, mount);
        Some(out)
    }

    /// A car's placement: its render rotation (rows: the car's axes) at its place.
    fn car_transform(c: &CarShot) -> Mat4 {
        affine(&c.pose.rotation, c.pose.position)
    }

    /// Car `k`'s model (a field car's own; the player's when it has none).
    fn model_of(&self, k: usize) -> Option<&RaceCar> {
        let own = k.checked_sub(1).and_then(|j| *self.field_of.get(j)?);
        own.and_then(|j| self.field_cars.get(j)).or(self.car.as_ref())
    }

    /// Draws player `p`'s view of the race into its own `w` x `h` target; returns the target's texture (for a quad).
    pub fn picture(
        &mut self,
        r: &mut dyn Renderer,
        (p, rows): (usize, u32),
        v: &ViewFrame,
        w: u32,
        h: u32,
    ) -> Res<TextureId> {
        self.at = p.min(PLAYERS - 1);
        self.rows = rows.max(1);
        let (t, tex) = match self.views[self.at].target {
            Some((t, tex, tw, th)) if (tw, th) == (w, h) => (t, tex),
            Some((t, _, _, _)) => {
                r.resize_target(t, w, h).map_err(|e| e.to_string())?;
                let tex = r.target_texture(t).map_err(|e| e.to_string())?;
                (t, tex)
            }
            None => {
                let t = match self.spare.pictures.pop() {
                    Some(t) => {
                        r.resize_target(t, w, h).map_err(|e| e.to_string())?;
                        t
                    }
                    None => r.create_target(w, h).map_err(|e| e.to_string())?,
                };
                let tex = r.target_texture(t).map_err(|e| e.to_string())?;
                (t, tex)
            }
        };
        self.views[self.at].target = Some((t, tex, w, h));
        self.render(r, t, v)?;
        Ok(tex)
    }

    /// Draws a view of the race into `target`.
    pub fn render(&mut self, r: &mut dyn Renderer, target: TargetId, v: &ViewFrame) -> Res<()> {
        use crate::race_stats::{self as fs, RaceStat as Stat};
        let t_course = std::time::Instant::now();
        let spot = match self.spot.as_mut() {
            Some(a) => a.view(v, self.key.draw.frame),
            None => None,
        };
        let v = spot.as_ref().unwrap_or(v);
        // MIRROR: GT2's own view (its in-car eye) for the mirror, before the hood view moves the eye
        let gt2_view = v.camera;
        let hooded = self.hood_view(v);
        let v = hooded.as_ref().unwrap_or(v);
        let camera = carlook_camera(v).unwrap_or_else(|| RaceDraw::camera(&v.camera));
        // G3c: the course's view rules (sections out of view, LOD with its fade, curved sections near only)
        let base = &self.course.base;
        let frame = self.key.draw.frame;
        let view = self
            .course
            .view
            .frame(base.items.len(), &camera, v.camera.lod_zoom as f32, |i| {
                frame.map(|f| mat4_mul(&f, &base.items[i].transform))
            });
        // GT4's visibility lists hide what they leave out; their cells are in the record's frame,
        // so an imported course's eye is taken back into it (record = (p + origin) / scale)
        let mut view = view;
        if let Some(l) = &self.course.lists {
            let eye = frame.map_or(camera.eye, |f| record_point(&f, camera.eye));
            l.hide(eye, &mut view, base.items.len());
        }
        let mut scene = match frame {
            // an imported course: its records' frame moved and scaled to the race's
            Some(f) => {
                let posed = base.posed(|i| Some(mat4_mul(&f, &base.items[i].transform)));
                Scene::viewed(&posed, camera, &[], &view)
            }
            None => Scene::viewed(base, camera, &[], &view),
        };
        // HITCH: course items shown and hidden since the last picture (visibility lists, sections, LOD levels)
        let n = base.items.len();
        let drawn = |k: usize| view.doors.get(k).is_none_or(|d| *d != 0.0);
        let shown = &mut self.views[self.at].shown;
        if shown.len() == n {
            let (mut on, mut off) = (0, 0);
            for (k, was) in shown.iter_mut().enumerate() {
                let now = drawn(k);
                if now != *was {
                    if now {
                        on += 1
                    } else {
                        off += 1
                    }
                    *was = now;
                }
            }
            fs::add(Stat::ItemsShown, on);
            fs::add(Stat::ItemsHidden, off);
        } else {
            *shown = (0..n).map(drawn).collect();
        }
        fs::since(Stat::CourseNs, t_course);
        let t_cars = std::time::Instant::now();
        let mut shadow_ns = 0u64;
        self.last = None;
        if self.at == 0 {
            self.suns.clear();
        }
        let field = field_standins(v);
        // each car's light and palette row as the main view drew it (the mirror draws the cars the same way)
        let mut lights: Vec<(Option<RaceCarLight>, u8)> = Vec::new();
        if let Some(car) = &self.car {
            let mut notes = Vec::new();
            // the live cube (COAT, legacy CUBEREFL2): 0.6 m over the view's car; GTL_COAT_CUBE=0 leaves it out (the
            // sky probe alone)
            let faces = r.quality().cube_faces();
            let cube = (live_cube_on() && faces > 0 && !v.cars.is_empty()).then(|| {
                let t = &v.cars[usize::from(v.camera.mode.target).min(v.cars.len() - 1)];
                let p = to_draw(t.pose.position);
                [p[0], p[1] + 0.6, p[2]]
            });
            scene.env = Some(ReflectionEnv {
                sky: self.probe,
                cube: cube.map(|p| LiveCube {
                    fresh: !self.views[self.at].drawn,
                    slot: self.at as u8,
                    faces,
                    ..LiveCube::at(p)
                }),
            });
            self.views[self.at].drawn = true;
            let shade_on = car_shade_on();
            // GHOST: the ghost is drawn after the cars, as the player's car, see-through by GT2's display rule
            let ghost_at = v.cars.len() + field.len();
            let ghost_look = self.ghost.filter(|_| v.ghost.is_some());
            let ghost_shot = v.ghost.filter(|_| ghost_look.is_some());
            for (k, c) in v.cars.iter().chain(&field).chain(ghost_shot.iter()).enumerate() {
                let see_through = ghost_look.filter(|_| {
                    k == ghost_at && crate::ghost::GhostDisplay::current().see_through(v.camera.eye, c.pose.position)
                });
                // G6: a field car draws with its own model (the player's when it has none)
                let car = field_model(&self.field_of, &self.field_cars, k, v.cars.len()).unwrap_or(car);
                // S6: the road's shade under the wheel contacts, eased, through the course's law; the palette row
                // the light takes (the physics' at night on a PS1 course, else 0)
                let t0 = std::time::Instant::now();
                let mut shade_note = String::new();
                let (light, row) = match car.light {
                    Some(l) if shade_on => {
                        let pose = car.shadow_pose(c);
                        let contacts = pose.contacts.map(|p| frame.map_or(p, |f| record_point(&f, p)));
                        let under = self.road.as_ref().and_then(|rs| rs.under(&contacts));
                        if self.ease.len() <= k {
                            self.ease.resize(k + 1, ShadeEase::default());
                        }
                        if spot.is_some() {
                            self.ease[k].reset();
                        }
                        let [a, b] = self.ease[k].step(under.map(|u| u.0), v.time_s);
                        let l = l.in_shade(a, b);
                        let row = l.row_for(c.look.light_row);
                        let us = t0.elapsed().as_secs_f64() * 1e6;
                        shade_note = format!(
                            ", shade a {a:.2} b {b:.2} ({}) terms {:.2}/{:.2}/{:.2} sun shadow {:.2}, {:.1} us",
                            match under {
                                Some((u, n)) => format!("road {:.2} {:.2} under {n} wheels", u[0], u[1]),
                                None => "no road under the wheels".into(),
                            },
                            l.shade.terms[0],
                            l.shade.terms[1],
                            l.shade.terms[2],
                            l.shade.shadow,
                            us
                        );
                        (Some(l.at_row(row)), row)
                    }
                    Some(l) => {
                        // as before S6: a PS1 course's physics row (moved by the spot aid: the class of the road
                        // there, as the physics would give it), 0 elsewhere
                        let row = match (l.source == draw::CarLightSource::StandIn, &spot, &self.road) {
                            (false, _, _) => 0,
                            (true, Some(_), Some(rs)) => {
                                let pose = car.shadow_pose(c);
                                let contacts = pose.contacts.map(|p| frame.map_or(p, |f| record_point(&f, p)));
                                rs.under(&contacts).map_or(c.look.light_row, |(u, _)| {
                                    course::native::shade_class(u.map(|x| (x * 255.0).round() as u8))
                                })
                            }
                            (true, _, _) => c.look.light_row,
                        };
                        (Some(l.at_row(row)), row)
                    }
                    None => (None, c.look.light_row),
                };
                lights.push((light, row));
                let (cs, pick) = car.scene(c, k, &v.camera, camera, light, row, cube, false, see_through.is_some());
                // CARSHADOW: the contact shadow always; the sun shadow by day and at dusk, its strength the car's
                // sun-shade factor (the car light's, 1 in the open)
                let mut shade = "none".to_string();
                let (contact_on, sun_on) = car_shadow_parts();
                // the look back from GT2's in-car eye: GT2 draws no own car in an inside view (the hood view is outside)
                let m = &v.camera.mode;
                let inside = m.look_back && m.player_view == 0 && k == usize::from(m.target);
                if pick.shadow
                    && !inside
                    && contact_on
                    && let Some(sh) = &car.shadow
                {
                    let pose = car.shadow_pose(c);
                    for it in sh.contact(&pose, scene.exposure) {
                        scene.add(it);
                    }
                    shade = "contact".into();
                    let sun = light.as_ref().and_then(ShadowSun::of).filter(|_| {
                        let d2: f64 = (0..3).map(|a| (c.pose.position[a] - v.camera.eye[a]).powi(2)).sum();
                        sun_on && d2.sqrt() < f64::from(draw::carshadow::SUN_SHADOW_REACH_M)
                    });
                    if let Some(sun) = sun {
                        let t_sun = std::time::Instant::now();
                        if self.shadows.is_none() {
                            self.shadows = Some(ShadowTargets::new(r, std::mem::take(&mut self.spare.shadows)).map_err(|e| format!("car shadow: {e}"))?);
                        }
                        // SHADOWSLOPE: the road's height under a point (draw frame), so the shadow lies on the road
                        let road = self.road.as_ref().map(|rs| {
                            move |p: [f32; 3]| -> Option<f32> {
                                let h = rs.height(frame.map_or(p, |f| record_point(&f, p)))?;
                                Some(frame.map_or(h, |f| h * f[0][0] + f[3][1]))
                            }
                        });
                        let road = road.as_ref().map(|f| f as &dyn Fn([f32; 3]) -> Option<f32>);
                        if let Some(t) = self.shadows.as_mut() {
                            let had = self.suns.iter().find(|s| s.0 == k).map(|s| s.1.clone());
                            let drawn = match had {
                                Some(d) => Ok(Some(d)),
                                None => {
                                    fs::add(Stat::SunShadow, 1);
                                    t.sun(r, k, &pose, &sh.footprint, &sun, cs.items(), scene.exposure, road)
                                }
                            };
                            match drawn {
                                Ok(Some(d)) => {
                                    if self.suns.iter().all(|s| s.0 != k) {
                                        self.suns.push((k, d.clone()));
                                    }
                                    let cells = d.items.len();
                                    for it in d.items {
                                        scene.add(it);
                                    }
                                    shade = format!(
                                        "contact + sun {:.2} box {:.2} x {:.2} m, {} of {} points on the road ({:.3} to {:.3} m off the plane), {cells} triangles",
                                        sun.darkness,
                                        d.size[0],
                                        d.size[1],
                                        d.on_road,
                                        (draw::carshadow::SUN_GRID + 1).pow(2),
                                        d.off_plane[0],
                                        d.off_plane[1]
                                    );
                                    if let Some((_, n)) = pose.plane() {
                                        // the sun's height over the road's plane and the plane's tilt (degrees)
                                        let d: f32 = (0..3).map(|a| n[a] * sun.toward[a]).sum();
                                        shade += &format!(
                                            " (sun {:.1} deg over the plane, plane tilt {:.1} deg, sun {:.1} deg up)",
                                            d.clamp(-1.0, 1.0).asin().to_degrees(),
                                            n[1].clamp(-1.0, 1.0).acos().to_degrees(),
                                            sun.toward[1].clamp(-1.0, 1.0).asin().to_degrees()
                                        );
                                    }
                                }
                                Ok(None) => shade = "contact (sun too low over the road)".into(),
                                Err(e) => shade = format!("contact (sun shadow: {e})"),
                            }
                        }
                        shadow_ns += u64::try_from(t_sun.elapsed().as_nanos()).unwrap_or(u64::MAX);
                    }
                }
                for it in cs.items().iter().filter(|_| !inside) {
                    if let Some(g) = &see_through {
                        for d in g.draws(it) {
                            scene.add(d);
                        }
                        continue;
                    }
                    // G3c: lit by a night course's lamps
                    let lamp = if self.course.look.lamps.is_empty() {
                        0.0
                    } else {
                        draw::LAMP_CAR
                    };
                    scene.add(DrawItem { lamp, ..*it });
                }
                // the frame's light is the cars' (CARFIX: one car-light rule on every course; course faces are
                // unlit or pre-lit, so only the cars take it); the view's own car's row sets it
                if car.light.is_some()
                    && !v.cars.is_empty()
                    && k == usize::from(v.camera.mode.target).min(v.cars.len() - 1)
                {
                    scene.light = cs.light;
                }
                let fl = &c.wheels[0];
                notes.push(format!(
                    "{}: level {:?}, wheels {:?}, shadow {}, light row {} (drawn {row}{shade_note}), brake {}, shine {:.2}, FL steer {:.2} deg spin {:.1} deg camber {:.2} deg place ({:.4}, {:.4}, {:.4}), race tire front {}",
                    if k == ghost_at && ghost_shot.is_some() {
                        let d: f64 = (0..3)
                            .map(|a| (c.pose.position[a] - v.camera.eye[a]).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        format!(
                            "ghost ({}, {d:.1} m from the eye, at {:.2} {:.2} {:.2})",
                            if see_through.is_some() { "see-through" } else { "as a car" },
                            c.pose.position[0],
                            c.pose.position[1],
                            c.pose.position[2]
                        )
                    } else {
                        format!("car {k}")
                    },
                    pick.level,
                    pick.wheels,
                    shade,
                    c.look.light_row,
                    c.look.braking,
                    c.look.shine,
                    fl.steer.to_degrees(),
                    fl.spin.to_degrees(),
                    fl.camber.to_degrees(),
                    fl.place[0],
                    fl.place[1],
                    fl.place[2],
                    {
                        let f = TireFit::race(&c.look.tires[0], car.inset);
                        format!("r {:.4} w {:.4} hub {:.4} plane {:.4}", f.radius, f.width, f.hub_half, f.hub_plane)
                    },
                ));
            }
            self.last = Some(notes.join("; "));
        }
        // WHEELFX: the wheels' smoke and dust, camera-facing soft sprites blended far to near with the scene's other
        // blended draws, lit by the course's time of day
        if let Some(fx) = &self.fx {
            let t_fx = std::time::Instant::now();
            let light = self
                .car
                .as_ref()
                .and_then(|c| c.light)
                .map_or(1.0, |l| draw::wheelfx::light_of(l.time));
            let items = fx.items(&v.puffs, v.alpha as f32, &camera, scene.exposure, light);
            fs::add(Stat::WheelFx, items.len() as u64);
            for it in items {
                scene.add(it);
            }
            fs::since(Stat::WheelFxNs, t_fx);
        }
        // G3c: drawn at 4x (2x on a software adapter) with the course's look, the CRT last. A view of split screen has
        // half the screen's lines, so half the scale: together the views have the pixels of one picture
        let cars_ns = u64::try_from(t_cars.elapsed().as_nanos()).unwrap_or(u64::MAX);
        fs::add(Stat::SunShadowNs, shadow_ns);
        fs::add(Stat::CarsNs, cars_ns.saturating_sub(shadow_ns));
        let t_look = std::time::Instant::now();
        // (and below High quality a smaller one, and no glow on Low)
        let q = r.quality();
        let mut look = self.course.look.picture(q.scale(r.info().software, self.rows), camera.eye);
        look.bloom = look.bloom.filter(|_| q.bloom());
        let frame = scene.frame();
        fs::set(Stat::RaceItems, frame.items.len() as u64);
        let done = r.render_look(target, &frame, &look).map_err(|e| e.to_string());
        fs::since(Stat::LookNs, t_look);
        done?;
        // MIRROR: GT2's rear-view mirror over the hood view (GT2 wants it in its in-car view)
        if gt2_view.mirror.is_some() && v.camera.mode.hood && !self.mirror_failed {
            // GHOST: the ghost is the last car when it is shown (its light the last of `lights`)
            let ghost = v.ghost.filter(|_| self.ghost.is_some() && self.car.is_some());
            let cars: Vec<CarShot> = v.cars.iter().chain(&field).chain(ghost.iter()).copied().collect();
            let ghost = ghost.map(|_| cars.len() - 1);
            let own = usize::from(v.camera.mode.target);
            match self.mirror_pass(
                r,
                target,
                &gt2_view,
                (&cars, v.cars.len()),
                own,
                ghost,
                &lights,
                scene.light,
                scene.exposure,
            ) {
                Ok(note) => {
                    let line = self.last.take().map_or(note.clone(), |l| format!("{l}; {note}"));
                    self.last = Some(line);
                }
                Err(e) => {
                    self.mirror_failed = true;
                    crate::race::log(&format!(
                        "race picture: rear-view mirror: {e}; the race draws without it"
                    ));
                }
            }
        }
        Ok(())
    }

    /// MIRROR: draws GT2's rear-view mirror of the view `gt2` (its own camera, the in-car eye) over `target` (the
    /// picture's own target; another target gets none): the whole course as the main view's rules show it from there
    /// ([`draw::CourseView::mirror_frame`]), the `cars` (the first `raced` of them in the race, each with its own
    /// model) but the view's own car `own` (GT2 draws no own car in an inside view), each with its `lights` entry,
    /// under the frame's `light` and `exposure`; no shadows, coat or smoke. Returns the log's note.
    #[allow(clippy::too_many_arguments)]
    fn mirror_pass(
        &mut self,
        r: &mut dyn Renderer,
        target: TargetId,
        gt2: &CameraShot,
        (cars, raced): (&[CarShot], usize),
        own: usize,
        ghost: Option<usize>,
        lights: &[(Option<RaceCarLight>, u8)],
        light: engine_render::Light,
        exposure: f32,
    ) -> Res<String> {
        let t0 = std::time::Instant::now();
        let Some((_, _, w, h)) = self.views[self.at].target.filter(|t| t.0 == target) else {
            return Ok("mirror: not on this target".into());
        };
        let Some(rect) = race_mirror::rect(w, h) else {
            return Ok("mirror: the picture is too small".into());
        };
        let samples = r.quality().mirror_samples(race_mirror::SUPERSAMPLE);
        let (tw, th) = (rect[2] * samples, rect[3] * samples);
        match self.mirror.as_mut() {
            Some(m) => m.resize(r, tw, th)?,
            None => {
                let below = self.course.look.horizon.map(|h| h.below);
                self.mirror = Some(race_mirror::MirrorTarget::new(r, tw, th, below, self.spare.mirror.take())?);
            }
        }
        let Some(m) = self.mirror.as_ref() else {
            return Ok("mirror: no target".into());
        };
        let Some(mcam) = gt2.mirror_view() else {
            return Ok("mirror: no shot".into());
        };
        let camera = RaceDraw::camera(&mcam);
        let base = &self.course.base;
        let frame = self.key.draw.frame;
        let shape = (tw as f32 / th as f32, mcam.lod_zoom as f32);
        let mut view = self.course.view.mirror_frame(base.items.len(), &camera, shape, frame.as_ref(), |i| {
            frame.map(|f| mat4_mul(&f, &base.items[i].transform))
        });
        // (the main view's lists: GT4 picks them by the eye's place alone, and they choose each model's one level)
        if let Some(l) = &self.course.lists {
            l.hide(frame.map_or(camera.eye, |f| record_point(&f, camera.eye)), &mut view, base.items.len());
        }
        let sections = view.doors.iter().filter(|d| **d != 0.0).count();
        let mut scene = match frame {
            Some(f) => {
                let posed = base.posed(|i| Some(mat4_mul(&f, &base.items[i].transform)));
                Scene::viewed(&posed, camera, &[], &view)
            }
            None => Scene::viewed(base, camera, &[], &view),
        };
        scene.light = light;
        scene.exposure = exposure;
        // the horizon's fills as under the main view's sky: the clear above, the ground plane below
        if let Some(hz) = self.course.look.horizon {
            scene.clear = [hz.above[0], hz.above[1], hz.above[2], 1.0];
        }
        scene.clear[3] = 1.0;
        if let Some(g) = m.ground_item(&camera, exposure) {
            scene.add_first(g);
        }
        let mut drawn = 0;
        let mut ghost_note = "";
        // GHOST: the ghost's sheen reads the sky probe in the mirror (no live cube there)
        if ghost.is_some() {
            scene.env = Some(ReflectionEnv {
                sky: self.probe,
                cube: None,
            });
        }
        if let Some(car) = &self.car {
            for (k, c) in cars.iter().enumerate() {
                // (how far the car is down the mirror's view, meters: those ahead of the eye are not in it)
                let down: f64 = (0..3).map(|a| (mcam.eye[a] - c.pose.position[a]) * mcam.axes[a][2]).sum();
                if k == own || down < -MIRROR_CAR_M {
                    continue;
                }
                // each car's own model, as the main view draws it
                let car = field_model(&self.field_of, &self.field_cars, k, raced).unwrap_or(car);
                let (l, row) = lights.get(k).copied().unwrap_or((car.light, c.look.light_row));
                // GHOST: the ghost keeps its see-through look in the mirror (GT2's mirror draws it as a car)
                let look = self.ghost.filter(|_| {
                    ghost == Some(k) && crate::ghost::GhostDisplay::current().see_through(mcam.eye, c.pose.position)
                });
                let (cs, _) = car.scene(c, k, &mcam, camera, l, row, None, true, look.is_some());
                for it in cs.items() {
                    match &look {
                        Some(g) => {
                            for d in g.draws(it) {
                                scene.add(d);
                            }
                        }
                        None => scene.add(*it),
                    }
                }
                if ghost == Some(k) {
                    ghost_note = ", the ghost";
                    continue;
                }
                drawn += 1;
            }
        }
        let (mt, tex) = (m.target, m.texture);
        r.render(mt, &scene.frame()).map_err(|e| e.to_string())?;
        let quads = race_mirror::quads(rect, tex, tw, th);
        r.render_overlay(target, &race_mirror::overlay(&quads))
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "mirror: {} x {} at ({}, {}), {sections} course items, {drawn} cars{ghost_note}, {:.1} ms",
            rect[2],
            rect[3],
            rect[0],
            rect[1],
            t0.elapsed().as_secs_f64() * 1000.0
        ))
    }
}

/// COAT's open-sky hook: how much of the coat a car takes, 1 in the open. The coat reflects the sky and the
/// course around the car, so it dims with the car light's sky term (`shade.terms[0]`, the ambient and floor scale
/// the road shade law gives from b, the open sky, and a), not with the sun-shadow factor F (`sun_shade`): a car in a
/// building's shadow under an open sky keeps its sky reflection; under a bridge or in a tunnel it loses it.
pub fn coat_open(light: Option<&RaceCarLight>) -> f32 {
    light.map_or(1.0, |l| l.shade.terms[0].clamp(0.0, 1.0))
}

/// Whether a car part is left out of the shared coat by its name (COAT: [`draw::coat_skipped`]).
pub use draw::coat_skipped;

/// The live cube is drawn (COAT), unless `GTL_COAT_CUBE=0` (the sky probe alone: a slow machine, measuring).
fn live_cube_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("GTL_COAT_CUBE").map_or(true, |v| v != "0"))
}

/// RACELOD (measurement only; off unless `GTL_RACE_FIELD=N` is set): N stand-ins for the field (G6 is not built:
/// races hold one car), copies of car 0 ahead of the eye along the view at 10, 18, 26, 40, 60, 90, 130, 180 m, left
/// and right in turn by 3 m plus a tenth of the distance, so the other cars' levels and the frame time with a field
/// can be seen. `GTL_RACE_FIELD=-N` puts them behind at the same distances (MIRROR: the rear-view mirror's check).
fn field_standins(v: &ViewFrame) -> Vec<CarShot> {
    const AHEAD: [f64; 8] = [10.0, 18.0, 26.0, 40.0, 60.0, 90.0, 130.0, 180.0];
    let Some(n) = std::env::var("GTL_RACE_FIELD").ok().and_then(|s| s.parse::<i64>().ok()) else {
        return Vec::new();
    };
    // MIRROR: a negative count puts the cars behind (the rear-view mirror's check)
    let (n, ahead) = (n.unsigned_abs() as usize, if n < 0 { -1.0 } else { 1.0 });
    let Some(c0) = v.cars.first() else {
        return Vec::new();
    };
    let flat = |a: [f64; 3]| {
        let l = a[0].hypot(a[2]);
        if l > 1e-9 { [a[0] / l, 0.0, a[2] / l] } else { [0.0; 3] }
    };
    let back = flat(column(&v.camera.axes, 2));
    let right = flat(column(&v.camera.axes, 0));
    AHEAD
        .iter()
        .take(n)
        .enumerate()
        .map(|(k, &d)| {
            let side = (3.0 + 0.1 * d) * if k % 2 == 0 { 1.0 } else { -1.0 };
            let mut c = *c0;
            for a in 0..3 {
                let o = -back[a] * d * ahead + right[a] * side;
                c.pose.position[a] += o;
                c.look.shadow_position[a] += o;
            }
            c
        })
        .collect()
}

/// CARLOOK (discovery, measurement only; off unless `GTL_CARLOOK_CAM` is set): a fixed camera on car 0 in the car's
/// own frame ([`CarLook::named`]), so cars of every title are seen the same way.
fn carlook_camera(v: &ViewFrame) -> Option<Camera> {
    let look = CarLook::named(&std::env::var("GTL_CARLOOK_CAM").ok()?)?;
    let c = v.cars.first()?;
    let (eye, target, up) = look.place(c.pose.position, &c.pose.rotation);
    Some(Camera {
        eye: to_draw(eye),
        target: to_draw(target),
        up: to_draw(up),
        fov_y: look.fov_deg.to_radians() as f32,
        near: 0.05,
        center: [0.0, 0.0],
        x_scale: 1.0,
    })
}

#[cfg(test)]
mod tests;
