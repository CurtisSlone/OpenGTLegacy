//! GT1's courses straight from the disc, in GT1's own units (they need not match the
//! converted OVol, which held them in GT2's 1/64 m form with GT2 VRAM packing) and in OVol's world frame:
//!
//! * the course list ([`list`]): SYSTEM.DAT's internal names, course records and shown names; course `k` is
//!   COURSE.DAT entries `2k` (the TIM bundle) and `2k + 1` (the course model file, [`gtps`]);
//! * the records of one course ([`build`]): `Physics` ([`physics`]), the drawing ([`view`], [`tex`], [`cells`])
//!   and the scene from the course's own SYSTEM.DAT record and its BG.DAT sky ([`scene`]);
//! * a course that is made of two of the disc's ([`splice`]: Special Stage City);
//! * the sky dome ([`sky`]): BG.DAT's model and TIM bundle as the resident group `sky`, camera-centered.
//!
//! **Frame.** GT1's course file holds world points as (x, height, z) (track vertices as (x, z, height)) in a frame
//! that, read as right-handed with +y up, is the mirror image of the course: Trial Mountain runs clockwise seen from
//! above where GT2's, GT3's and GT4's run counterclockwise, and every face's stored front faces away. [`to_ovol`]
//! negates z on every position, direction and wall end; index orders are kept, so the mirror back also turns each
//! face's front the right way round.

pub mod cells;
pub mod gtps;
pub mod physics;
pub mod sky;
pub mod splice;
pub mod tex;
pub mod view;

use ovol::format::Error;
use ovol::models::records::catalog::{CourseLine, Region, SourceFacts};
use ovol::models::records::course::{CarLightRow, Cell, Course, DrawSections, Physics, Reflection, Scene, Sky};
use ovol::models::records::origin::{Found, Input, Origin, Step, Tool};
use ovol::models::records::texture::TexSet;

use crate::draw::model::arc_entry;

/// A GT1 world point or direction (x, height, z as the file holds them) in OVol's world frame: z negated (see the
/// module's "Frame"; saturating, so a stored `i32::MIN` cannot overflow). Index orders are kept by the callers.
pub fn to_ovol(p: [i32; 3]) -> [i32; 3] {
    [p[0], p[1], p[2].saturating_neg()]
}

/// The courses' archive.
pub const COURSE_DAT: &str = "COURSE.DAT";
/// The skies' archive.
pub const BG_DAT: &str = "BG.DAT";

/// One course of SYSTEM.DAT's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its number (COURSE.DAT entries `2k`, `2k + 1`).
    pub k: usize,
    /// The internal name (`rev_outbahn`, `2p_autumn`, `TC_lisence`).
    pub name: String,
    /// The shown name (`SPECIAL STAGE R11 II`).
    pub shown: String,
    /// The 16-byte course record (byte 0 sky | night << 7, 1..3 depth cue, three car light rows r, g, b, percent).
    pub record: [u8; 16],
}

impl Entry {
    /// The content ID: `gt1-` and the internal name, lowercase, `_` as `-` (`gt1-rev-outbahn`, `gt1-tc-lisence`).
    pub fn id(&self) -> String {
        format!("gt1-{}", self.name.to_ascii_lowercase().replace('_', "-"))
    }

    /// The sky: BG.DAT entries `2n`, `2n + 1`.
    pub fn sky(&self) -> u8 {
        self.record[0] & 0x7F
    }

    /// The night bit (byte 0 bit 7: the depth cue on, GTMAIN `80024BAC`).
    pub fn night(&self) -> bool {
        self.record[0] & 0x80 != 0
    }

    /// The course this one runs in reverse: a `rev_` name's course (`arcade_rev_outbahn` -> `arcade_outbahn`).
    pub fn reverse_of(&self) -> Option<String> {
        let n = self.name.to_ascii_lowercase();
        let (head, tail) = n.split_once("rev_")?;
        Some(format!("gt1-{}", format!("{head}{tail}").replace('_', "-")))
    }

    /// The three car light rows (GT2's `.crsinfo` rows from GT1's: the color's 5-bit channels widened to 8, the
    /// percent as 4.12, `floor(pct * 4096 / 100)`).
    pub fn car_light(&self) -> [CarLightRow; 3] {
        let w = |x: u8| (x & 31) << 3 | (x & 31) >> 2;
        std::array::from_fn(|i| {
            let r = &self.record[4 + 4 * i..8 + 4 * i];
            CarLightRow {
                rgb: [w(r[0]), w(r[1]), w(r[2])],
                factor_4_12: (u32::from(r[3]) * 4096 / 100) as u16,
            }
        })
    }
}

fn u16_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or_else(|| Error(format!("SYSTEM.DAT: no u16 at {o:#x}")))
}

/// SYSTEM.DAT's courses (GTMAIN `80069FB8`): the internal names from 0x48 (length-prefixed, the length counting the
/// NUL; count at 0x0C), the 16-byte records from the next 4-byte boundary, then the shown names.
pub fn list(d: &[u8]) -> Result<Vec<Entry>, Error> {
    if d.get(..9) != Some(b"@(#)GTENV") {
        return Err(Error("SYSTEM.DAT: not a @(#)GTENV file".into()));
    }
    let n = u16_at(d, 0xC)?;
    let walk = |mut p: usize| -> Result<(Vec<String>, usize), Error> {
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            let l = usize::from(*d.get(p).ok_or_else(|| Error("SYSTEM.DAT: names past the end".into()))?);
            let s = d
                .get(p + 1..p + l.max(1))
                .ok_or_else(|| Error("SYSTEM.DAT: name past the end".into()))?;
            v.push(s.iter().map(|&b| char::from(b)).collect());
            p += l + 1;
        }
        Ok((v, p))
    };
    let al = |x: usize| (x + 3) & !3;
    let (names, e) = walk(0x48)?;
    let rec = al(e);
    let (shown, _) = walk(al(rec + 16 * n))?;
    names
        .into_iter()
        .zip(shown)
        .enumerate()
        .map(|(k, (name, shown))| {
            let record = d
                .get(rec + 16 * k..rec + 16 * k + 16)
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| Error("SYSTEM.DAT: course record past the end".into()))?;
            Ok(Entry { k, name, shown, record })
        })
        .collect()
}

/// The courses to build: each content ID once, from its first course number (the license courses repeat their
/// internal name for each test: `TC_lisence` is courses 46 and 47).
pub fn unique(list: &[Entry]) -> Vec<&Entry> {
    let mut seen = std::collections::BTreeSet::new();
    list.iter().filter(|e| seen.insert(e.id())).collect()
}

/// A course's records.
pub struct CourseRecords {
    pub course: Course,
    pub physics: Physics,
    pub cells: Vec<Cell>,
    pub tex: TexSet,
    /// Faces whose texels lie in no single TIM (drawn untextured).
    pub texture_misses: usize,
    /// Textures only billboards draw from.
    pub billboard_only: Vec<u32>,
    /// The sky dome's textures (BG.DAT's TIMs, after the course's in the texture set).
    pub sky_textures: Vec<u32>,
    /// Sky faces whose TIM is not in the sky's bundle (drawn untextured).
    pub sky_misses: usize,
}

/// The scene settings from the course's own record and sky.
pub fn scene(e: &Entry, fills: ([u8; 3], [u8; 3]), c: &gtps::CourseFile) -> Scene {
    Scene {
        crs_index: e.k as u16,
        crs_flags: u16::from(e.record[0] & 0x80),
        car_light: e.car_light(),
        sky: Sky {
            index: u16::from(e.sky()),
            name: format!("{BG_DAT} sky {}", e.sky()),
            above: fills.0,
            below: fills.1,
        },
        reflection: if e.night() { Reflection::Night } else { Reflection::Day },
        parallax: None,
        draw: DrawSections {
            cell_m: cells::CELL_M as f32,
            min_cells: 0,
            object_gap_m: 0.0,
            object_min_cells: 0,
            groups: c.sections.iter().map(|s| s.mask).collect(),
            hide: Vec::new(),
            objects: Vec::new(),
        },
    }
}

/// A course's origin: made by `ovol-install gt1data` ([`crate::cars::TOOL`]), inputs by name (the two COURSE.DAT
/// entries, SYSTEM.DAT, the sky's BG.DAT TIM bundle and model entries; no SHA-256: the disc parts hold the files), found on `disc`
/// under `COURSE.DAT pair <k>`.
pub fn origin(e: &Entry, disc: &str) -> Origin {
    let input = |name: String| Input { name, sha: None };
    Origin {
        made_by: vec![Step {
            tool: Tool {
                name: crate::cars::TOOL.into(),
                version: Some(crate::cars::VERSION),
            },
            settings: Vec::new(),
        }],
        inputs: vec![
            input(format!("{COURSE_DAT}#{}", 2 * e.k)),
            input(format!("{COURSE_DAT}#{}", 2 * e.k + 1)),
            input(crate::cars::SYSTEM.into()),
            input(format!("{BG_DAT}#{}", 2 * usize::from(e.sky()))),
            input(format!("{BG_DAT}#{}", 2 * usize::from(e.sky()) + 1)),
        ],
        parts: Vec::new(),
        found_on: vec![Found {
            disc: disc.to_string(),
            code: format!("{COURSE_DAT} pair {}", e.k),
        }],
    }
}

/// A course's catalog line: the shown name, the route length; `reverse_of` is the caller's ([`Entry::reverse_of`]).
pub fn course_line(c: &Course, origin: &Origin) -> CourseLine {
    CourseLine {
        id: c.id.clone(),
        names: c.names.clone(),
        length_m: c.length_m,
        layout: None,
        surface: None,
        reverse_of: None,
        source: SourceFacts {
            edition_of: None,
            region: origin.found_on.first().and_then(|f| Region::of_serial(&f.disc)),
        },
    }
}

/// A course as read from the disc, before its sky and its drawing cells: what [`splice`] joins two of.
pub struct Parts {
    pub id: String,
    pub shown: String,
    pub physics: Physics,
    pub view: view::View,
    /// Each section's center, meters.
    pub centers: Vec<[f64; 3]>,
    pub scene: Scene,
    sky: sky::SkyModel,
    sky_tims: Vec<u8>,
}

/// Course `e`'s parts from COURSE.DAT and BG.DAT (both whole, as on the disc).
pub fn read(e: &Entry, course_dat: &[u8], bg_dat: &[u8]) -> Result<Parts, Error> {
    let id = e.id();
    let entry = |d: &[u8], arch: &str, n: usize| arc_entry(d, n).map_err(|x| Error(format!("{arch}#{n}: {}", x.0)));
    let file = gtps::CourseFile::parse(&entry(course_dat, COURSE_DAT, 2 * e.k + 1)?)
        .map_err(|x| Error(format!("{COURSE_DAT}#{}: {}", 2 * e.k + 1, x.0)))?;
    let (tims, vram) = tex::bundle(&entry(course_dat, COURSE_DAT, 2 * e.k)?)
        .map_err(|x| Error(format!("{COURSE_DAT}#{}: {}", 2 * e.k, x.0)))?;
    let sky_n = 2 * usize::from(e.sky()) + 1;
    let sky = sky::SkyModel::parse(&entry(bg_dat, BG_DAT, sky_n)?)
        .map_err(|x| Error(format!("{BG_DAT}#{sky_n}: {}", x.0)))?;
    let view = view::view(&file, &tims, &vram);
    if view.meshes.is_empty() || view.textures.is_empty() {
        return Err(Error(format!("{id}: nothing drawn")));
    }
    Ok(Parts {
        physics: physics::physics(&id, &file),
        id,
        shown: e.shown.clone(),
        view,
        centers: file.sections.iter().map(|s| to_ovol(s.center).map(|x| f64::from(x) / physics::UNITS)).collect(),
        scene: scene(e, sky.fills, &file),
        sky,
        sky_tims: entry(bg_dat, BG_DAT, sky_n - 1)?,
    })
}

/// Course `e`'s records from COURSE.DAT and BG.DAT (both whole, as on the disc).
pub fn build(e: &Entry, course_dat: &[u8], bg_dat: &[u8]) -> Result<CourseRecords, Error> {
    finish(read(e, course_dat, bg_dat)?)
}

/// The records of a course's parts: the drawing split into cells, the sky added.
pub fn finish(p: Parts) -> Result<CourseRecords, Error> {
    let Parts { id, shown, physics, view, centers, scene, sky: sky_model, sky_tims } = p;
    let view::View {
        meshes,
        placed,
        mut materials,
        mut textures,
        texture_misses: misses,
        billboard_only,
    } = view;
    let starts: Vec<f64> = physics.sections.iter().map(|s| s.start_m).collect();
    let route = cells::split(physics.length_m, &starts, &centers, meshes, placed);
    let index = scene.sky.index;
    let sky = sky::build(index as u8, &sky_model, &sky_tims, materials.len() as u32, textures.len() as u32)
        .map_err(|x| Error(format!("{BG_DAT}#{}: {}", 2 * index, x.0)))?;
    let sky_textures = (textures.len() as u32..(textures.len() + sky.textures.len()) as u32).collect();
    materials.extend(sky.materials);
    textures.extend(sky.textures);
    let course = Course {
        id,
        names: vec![("en".into(), shown)],
        length_m: Some(route.length_m),
        cells: route.infos,
        materials,
        shared: route.shared,
        resident: vec![sky.group],
        lods: Vec::new(),
        scene: Some(scene),
        lighting: None,
        exposure: None,
        time: None,
        look: None,
        resident_draw: Vec::new(),
        sky_light: None,
    };
    Ok(CourseRecords {
        course,
        physics,
        cells: route.cells,
        tex: TexSet { textures },
        texture_misses: misses,
        billboard_only,
        sky_textures,
        sky_misses: sky.misses,
    })
}
