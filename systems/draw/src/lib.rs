//! OVol drawing records to engine-render.
//!
//! Three roles:
//!
//! * **Adapter** ([`load_car`], [`load_course`]): a `Car` record in, a [`DrawableCar`] out (placed meshes, parts,
//!   paints, levels of detail, wheels, lamps); a `Course` record in, a [`DrawableCourse`] out (resident groups,
//!   cells, the backdrop, the frame it asks for). Records are read only through the typed read path
//!   (`Ovol::read_record`; the catalog by `read_each` in tools). The Showroom, the CourseRunner and the game draw
//!   through these and never read the drawing records themselves.
//! * **Strategy** ([`Look`]): a title's own drawing rules, one per title, chosen per item by the volume its record
//!   is in. engine-render's `Renderer` is the other strategy (how pixels get drawn).
//! * **Decorator** ([`Decorator`], [`Scene`]): layers over a drawable that never change it: a course's light on a car
//!   ([`CourseLight`]), overlays ([`GridOverlay`]; a course's physics layers, [`CourseOverlay`], and its map,
//!   [`CourseMap`], built from a [`CourseGuide`]).
//!
//! Where a title's records need more than is drawn (sprites, LOD rules, reflections), the simplest correct thing is
//! drawn and the [`Report`] says what was left out.

mod carlight;
pub mod carshadow;
pub mod wheelfx;
mod coat;
mod convert;
mod course_look;
mod course_shade;
mod decorate;
mod drawable;
mod error;
mod guide;
pub mod gpu;
mod layer;
pub mod loadtime;
mod look;
mod overlay;
pub mod program;
pub mod wheels;
mod roadcells;
mod roadshade;
mod skylight;
mod skyprobe;
mod underlay;

pub use carlight::{
    CarLightSource, RaceCarLight, course_time, d4_level, gt2_reflection_map, night_set, row_level, stand_in_toward,
};
pub use carshadow::{CarShadow, Footprint, ShadowPose, ShadowSun, ShadowTargets};
pub use coat::{CarCoat, coat_mask, coat_skipped, put_coat, studio_env, studio_probe};
pub use convert::car::load_car;
pub use convert::conv::soft_glow_image;
pub use convert::course::load_course;
pub use convert::decode::texture_image;
pub use convert::{CarOptions, CourseOptions, LookOverrides};
pub use course_look::{
    CURVE_REACH_M, CourseLook, CourseView, FADE, ItemsView, LAMP_CAR, LAMP_GROUND, PICTURE_LINES, REACH,
};
pub use course_shade::CourseLists;
pub use decorate::{
    CarBraking, CarLightRow, CarReflection, CourseLight, DEFAULT_CLEAR, Decorator, GridOverlay, Scene, StudioLight,
    turned,
};
pub use drawable::{
    CellItems, Drawable, DrawableCar, DrawableCourse, GroupItems, ItemState, ItemVariant, Lamp, Level, Paint, Part,
    Pass, PassKind, Report, Sprite, SpriteTurn, Wheel,
};
pub use error::DrawError;
pub use guide::{CourseGuide, Gate, GateKind, GuideLine, Pose, Road, SectionMark, path_length};
pub use layer::{draw_layer, ps1_group_layer};
pub use look::{
    FrameLook, GT2_REFLECTION_MAPS, Gt3Look, Gt4Look, LineRole, Look, MapFrame, MapRef, PassLook, PlainLook, Ps1Look,
    ShadeCx, Title, course_light, look_of,
};
pub use overlay::{
    CourseLayer, CourseMap, CourseOverlay, LegendRow, gate_color, ground_color, line_color, map_to_world,
};
pub use roadshade::{
    CarShade, DEFAULT_NO_SKY_LEVEL, DEFAULT_NO_SUN_LEVEL, RoadShade, SHADE_EASE_S, ShadeEase, ShadeLaw, ShadeSource,
    WHEEL_REACH_M, level_terms,
};
pub use skylight::{
    DAY_OPEN, DUSK_SHARE, EnvSource, ExtraLight, FLOOR_SHARE, SUN_FALLBACK_AT, SUN_MIN_ELEVATION, SkyLight, Sun,
    SunSource, azimuth_elevation, lifted, open_level, sun_terms_scaled, toward_at,
};
pub use skyprobe::{BLUR_MIX, BLUR_SIGMA_DEG, GROUND_SHARE, PROBE_SIZE, SUN_PEAK, SUN_SPOT_DEG, SkyDome, SkyProbe};
