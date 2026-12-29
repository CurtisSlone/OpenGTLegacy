//! GT1's cars whole: every CAR.DAT body and every CARCADE.DAT arcade body as a `Car` (data
//! records from SYSTEM.DAT and CARINF.DAT, the drawing from the model pairs), its `TexSet` and its `Origin`, and the
//! volume's catalog built from them.
//!
//! * **IDs.** CAR.DAT body pair `k` (0..343) is `gt1-car-<k, 3 digits>`; its lit-lamp pair is `k + 344`.
//!   CARCADE.DAT pair `k` is `gt1-arcade-<k, 2 digits>` (no lit-lamp pair). The earlier port's OVol's IDs.
//! * **Bodies** ([`bodies`]): SYSTEM.DAT's car sections (GTMAIN's loader `80069FB8`): body `k`'s code, paints and
//!   shown name. A body's name is its maker (the code's first letter, [`maker`]) and SYSTEM.DAT's name, the race
//!   mark 0x7F left out. A race body (fifth code letter `r` and the 0x7F mark, [`Body::is_race`]) is `kind: Race`
//!   with `variant_of` its road body's ID ([`Sources::road_of`]; none when the code has no road body).
//! * **Arcade bodies.** CARCADE.DAT pair `i` copies the CAR.DAT body SYSTEM.DAT's arcade table names
//!   ([`arcade_bodies`]); the arcade car takes that body's name, data and rows (a `RowRef` to the arcade table row
//!   first) and `variant_of` that body's ID. Its drawing stays its own pair's.
//! * **Data.** A body whose code has a CARINF SPEC record gets that record's spec and price
//!   ([`crate::records::car`]) and its `RowRef`; every body gets a `RowRef` to its SYSTEM.DAT body row. The tire
//!   width and radius the model file gives fill the spec where SPEC left them empty (all of a body with no SPEC
//!   record). The tire width of a SPEC car is SPEC's.
//! * **Origin.** Made by `ovol-install gt1data` 1; inputs by name only (the pair entries `CAR.DAT#<n>`, then
//!   `SYSTEM.DAT` and, with a SPEC record, `CARINF.DAT`; no SHA-256: the disc parts' source entries hold each file's);
//!   found on the disc under `CAR.DAT pair <k>` / `CARCADE.DAT pair <k>`; identity parts
//!   `file <entry>` with the entry's SHA-256.

use ovol::format::{Error, sha256};
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{Car, CarFacts, CarKind, Description};
use ovol::models::records::catalog::{CarLine, Catalog, Region, SourceFacts};
use ovol::models::records::engine_sound;
use ovol::models::records::model::{RowRef, SoundRef};
use ovol::models::records::origin::{Found, Input, Origin, Part, Step, Tool};
use ovol::models::records::spec::CarSpec;
use ovol::models::records::texture::TexSet;

use crate::draw::car::{CarDrawing, PairFiles, drawing};
use crate::draw::model::{arc_entry, arc_len};
use crate::records::{self, CARINF};
use crate::rows::{self, Database};

/// This step, as each car's origin names it.
pub const TOOL: &str = "ovol-install gt1data";
/// Its version: another version makes the cars stale. 2: makers (maker ids) from the code's first letter through the
/// makers file's `gt1` letters ([`maker_id`]). 3: the spec fixes: SPEC's downforce
/// (+0x88, +0x89) and turbo block (+0x2D, +0x178) in the spec, a body's code in `Car.facts`. 4: `engine_sound`
/// from the SPEC row's sound banks (crate::sound, CARSOUND). 5: `tuning`, GT2's 50 shop items as generated part
/// options, written when the installer finds a GT2 install, else None.
/// 6: the events and licenses as `Event` and `License` records in `career.ovf` (`crate::career`).
/// 7: each course's finished racing lines (`RaceLines`, `systems/course`'s rules).
/// 8: Special Stage City (`crate::course::splice`) and its endurance event.
pub const VERSION: u32 = 8;
/// The bodies' archive.
pub const CAR_DAT: &str = "CAR.DAT";
/// The arcade bodies' archive.
pub const CARCADE: &str = "CARCADE.DAT";
/// SYSTEM.DAT, which lists the bodies.
pub const SYSTEM: &str = "SYSTEM.DAT";

/// GT1's maker by a car code's first letter (the ten makers of the US disc). None: not a car (`0logn`, the logo).
pub fn maker(code: &str) -> Option<&'static str> {
    Some(match code.as_bytes().first()? {
        b'a' => "Mazda",
        b'c' => "Chevrolet",
        b'd' => "Dodge",
        b'h' => "Honda",
        b'l' => "Aston Martin",
        b'm' => "Mitsubishi",
        b'n' => "Nissan",
        b's' => "Subaru",
        b't' => "Toyota",
        b'v' => "TVR",
        _ => return None,
    })
}

/// A car code's maker as a maker id: the code's first letter looked up in the makers' `gt1` letters (the `game`
/// volume's `Makers` record, the one every install writes). None: no maker has the letter (the logo `0logn`).
pub fn maker_id(code: &str, decided: &Decided) -> Option<String> {
    decided.gt1_maker(code.get(..1)?).map(str::to_string)
}

/// One CAR.DAT body's entry in SYSTEM.DAT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    /// The five-character code (`tstln`; a race body's fifth character is `r`).
    pub code: String,
    /// The paints: (CTEX paint index, color code character).
    pub paints: Vec<(u8, char)>,
    /// The shown name as stored (Latin-1; a leading 0x7F marks a race body).
    pub name: String,
}

impl Body {
    /// A race body: the code's fifth letter `r` and the name's 0x7F mark (`hacsr`, `\x7fACCORD Sedan`).
    pub fn is_race(&self) -> bool {
        self.code.as_bytes().get(4) == Some(&b'r') && self.name.starts_with('\u{7f}')
    }

    /// The name shown: the maker and SYSTEM.DAT's name, the race mark left out.
    pub fn shown_name(&self) -> String {
        let name = self.name.trim_start_matches('\u{7f}').trim();
        match maker(&self.code) {
            Some(m) => format!("{m} {name}"),
            None => name.to_string(),
        }
    }
}

fn u16_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or_else(|| Error(format!("SYSTEM.DAT: no u16 at {o:#x}")))
}

fn byte(d: &[u8], o: usize) -> Result<u8, Error> {
    d.get(o)
        .copied()
        .ok_or_else(|| Error(format!("SYSTEM.DAT: no byte at {o:#x}")))
}

/// SYSTEM.DAT's car bodies (GTMAIN `80069FB8`): after the course names (from 0x48, length-prefixed, the length
/// counting the NUL), the course records (16 bytes each) and the shown course names, each section 4-byte aligned: a
/// 0x20-byte head, then one 6-byte code per body (count at 0x0E), one paint list per body (u8 n, then n x {paint,
/// code}), one length-prefixed name per body.
pub fn bodies(d: &[u8]) -> Result<Vec<Body>, Error> {
    car_sections(d).map(|x| x.0)
}

/// SYSTEM.DAT's arcade table (header slot +0x30, after the body names, 4-byte aligned): one u16 per CARCADE.DAT
/// pair (count at 0x10), the CAR.DAT body that pair copies (its model file is that body's, byte for byte).
pub fn arcade_bodies(d: &[u8]) -> Result<Vec<usize>, Error> {
    car_sections(d).map(|x| x.1)
}

fn car_sections(d: &[u8]) -> Result<(Vec<Body>, Vec<usize>), Error> {
    if d.get(..9) != Some(b"@(#)GTENV") {
        return Err(Error("SYSTEM.DAT: not a @(#)GTENV file".into()));
    }
    let courses = u16_at(d, 0xC)?;
    let n = u16_at(d, 0xE)?;
    let al = |x: usize| (x + 3) & !3;
    let walk = |mut p: usize, k: usize| -> Result<(Vec<String>, usize), Error> {
        let mut v = Vec::with_capacity(k);
        for _ in 0..k {
            let l = usize::from(byte(d, p)?);
            let s = d
                .get(p + 1..p + 1 + l.saturating_sub(1))
                .ok_or_else(|| Error("SYSTEM.DAT: name past the end".into()))?;
            v.push(s.iter().map(|&b| char::from(b)).collect());
            p += l + 1;
        }
        Ok((v, p))
    };
    let (_, e) = walk(0x48, courses)?;
    let records = al(e);
    let (_, e) = walk(al(records + 16 * courses), courses)?;
    let head = al(e);
    let codes: Vec<String> = (0..n)
        .map(|k| {
            let o = head + 0x20 + 6 * k;
            let s = d
                .get(o..o + 6)
                .ok_or_else(|| Error("SYSTEM.DAT: code past the end".into()))?;
            Ok(s.iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).collect())
        })
        .collect::<Result<_, Error>>()?;
    let mut p = al(head + 0x20 + 6 * n);
    let mut paints = Vec::with_capacity(n);
    for _ in 0..n {
        let m = usize::from(byte(d, p)?);
        paints.push(
            (0..m)
                .map(|j| Ok((byte(d, p + 1 + 2 * j)?, char::from(byte(d, p + 2 + 2 * j)?))))
                .collect::<Result<Vec<_>, Error>>()?,
        );
        p += 1 + 2 * m;
    }
    let (names, e) = walk(al(p), n)?;
    let arcade = (0..u16_at(d, 0x10)?)
        .map(|k| u16_at(d, al(e) + 2 * k))
        .collect::<Result<Vec<_>, Error>>()?;
    let bodies = codes
        .into_iter()
        .zip(paints)
        .zip(names)
        .map(|((code, paints), name)| Body { code, paints, name })
        .collect();
    Ok((bodies, arcade))
}

/// Where a car's model pairs are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// CAR.DAT body pair `k` (its lit-lamp pair `k` + the body count).
    Body(usize),
    /// CARCADE.DAT pair `k`.
    Arcade(usize),
}

impl Slot {
    /// The content ID.
    pub fn id(self) -> String {
        match self {
            Slot::Body(k) => format!("gt1-car-{k:03}"),
            Slot::Arcade(k) => format!("gt1-arcade-{k:02}"),
        }
    }

    /// The car's code on the disc, as its origin names it.
    pub fn code(self) -> String {
        match self {
            Slot::Body(k) => format!("{CAR_DAT} pair {k}"),
            Slot::Arcade(k) => format!("{CARCADE} pair {k}"),
        }
    }
}

/// One car whole.
pub struct CarItem {
    /// Where its pairs are.
    pub slot: Slot,
    /// The car: data and drawing.
    pub car: Car,
    /// Its textures.
    pub textures: TexSet,
    /// Where it came from.
    pub origin: Origin,
}

/// What every car is built from: the archives, the bodies and the car database, read once.
pub struct Sources {
    car_dat: Vec<u8>,
    carcade: Option<Vec<u8>>,
    /// SYSTEM.DAT's bodies.
    pub bodies: Vec<Body>,
    /// SYSTEM.DAT's arcade table: per CARCADE.DAT pair, the body it copies.
    pub arcade: Vec<usize>,
    /// CARINF's rows.
    pub db: Database,
    /// The disc's identity (the serial), for each car's origin.
    pub identity: String,
    /// What the installers take from the `game` volume (the makers' code letters).
    pub decided: Decided,
}

impl Sources {
    /// Reads them from the disc (`identity`: the disc's, `crate::parts::identity`); `decided` names the makers.
    pub fn read(disc: &dyn DiscFiles, identity: &str, decided: &Decided) -> Result<Sources, Error> {
        let get = |p: &str| disc.file(p).ok_or_else(|| Error(format!("{p}: not in this image")));
        let (system, carinf) = (get(SYSTEM)?, get(CARINF)?);
        let car_dat = get(CAR_DAT)?;
        let bodies = bodies(&system)?;
        let pairs = arc_len(&car_dat)? / 2;
        if pairs != 2 * bodies.len() {
            return Err(Error(format!("{CAR_DAT}: {pairs} pairs for {} bodies", bodies.len())));
        }
        Ok(Sources {
            db: rows::database(&carinf, &system)?,
            car_dat,
            carcade: disc.file(CARCADE),
            arcade: arcade_bodies(&system)?,
            bodies,
            identity: identity.to_string(),
            decided: decided.clone(),
        })
    }

    /// The road body a race body belongs to: the body whose code is the race code with `n` for its fifth letter
    /// (`hacsr` -> `hacsn`). None for a road body, or a race body with no road body of its own (`afn7r`).
    pub fn road_of(&self, k: usize) -> Option<usize> {
        let b = self.bodies.get(k).filter(|b| b.is_race())?;
        let road = format!("{}n", b.code.get(..4)?);
        self.bodies.iter().position(|x| x.code == road)
    }

    /// Every car's slot: the bodies, then the arcade bodies.
    pub fn slots(&self) -> Result<Vec<Slot>, Error> {
        let mut v: Vec<Slot> = (0..self.bodies.len()).map(Slot::Body).collect();
        if let Some(c) = &self.carcade {
            v.extend((0..arc_len(c)? / 2).map(Slot::Arcade));
        }
        Ok(v)
    }

    /// A slot's pair entries: (name, inflated bytes), the day pair then the lit-lamp pair.
    fn pair_entries(&self, slot: Slot) -> Result<Vec<(String, Vec<u8>)>, Error> {
        let (arch, d, ks) = match slot {
            Slot::Body(k) => (CAR_DAT, &self.car_dat, vec![k, k + self.bodies.len()]),
            Slot::Arcade(k) => (
                CARCADE,
                self.carcade
                    .as_ref()
                    .ok_or_else(|| Error(format!("{CARCADE}: not in this image")))?,
                vec![k],
            ),
        };
        let mut v = Vec::new();
        for k in ks {
            for n in [2 * k, 2 * k + 1] {
                let b = arc_entry(d, n).map_err(|e| Error(format!("{arch}#{n}: {}", e.0)))?;
                v.push((format!("{arch}#{n}"), b));
            }
        }
        Ok(v)
    }

    /// One car whole.
    pub fn car(&self, slot: Slot) -> Result<CarItem, Error> {
        let id = slot.id();
        let bad = |e: Error| Error(format!("{id}: {}", e.0));
        let files = self.pair_entries(slot).map_err(bad)?;
        let pair = |i: usize| -> Option<PairFiles> {
            let (t, m) = (files.get(2 * i)?, files.get(2 * i + 1)?);
            Some(PairFiles {
                texture_name: t.0.clone(),
                texture: &t.1,
                model: &m.1,
            })
        };
        let day = pair(0).ok_or_else(|| bad(Error("no pair".into())))?;
        let d: CarDrawing = drawing(&day, pair(1).as_ref()).map_err(bad)?;
        // inputs by name only: the disc parts' source entries hold each file's SHA-256
        let input = |name: &str| Input {
            name: name.to_string(),
            sha: None,
        };
        let mut inputs: Vec<Input> = files.iter().map(|(n, _)| input(n)).collect();
        let (mut spec, mut description, mut rows) = (CarSpec::default(), Description::default(), Vec::new());
        let mut facts = None;
        let mut sound = None;
        // the body whose data the car carries: its own, or the one SYSTEM.DAT's arcade table says it copies
        let body_k = match slot {
            Slot::Body(k) => Some(k),
            Slot::Arcade(i) => self.arcade.get(i).copied().inspect(|_| {
                rows.push(RowRef {
                    file: SYSTEM.into(),
                    table: "arcade".into(),
                    row: Some(i as u32),
                    sha: None,
                });
            }),
        };
        if let Some(k) = body_k {
            let body = self.bodies.get(k).ok_or_else(|| bad(Error(format!("no body {k}"))))?;
            inputs.push(input(SYSTEM));
            rows.push(RowRef {
                file: SYSTEM.into(),
                table: "body".into(),
                row: Some(k as u32),
                sha: None,
            });
            if self.db.cars.contains_key(&body.code) {
                let c = records::car(&self.db, &body.code).map_err(bad)?;
                inputs.push(input(CARINF));
                (spec, description, sound) = (c.spec, c.description, c.sound);
                rows.extend(c.rows);
            }
            description.names = vec![("en".into(), body.shown_name())];
            description.maker = maker_id(&body.code, &self.decided);
            // a body's own code (an arcade car copies a body: the code stays the body's)
            if matches!(slot, Slot::Body(_)) {
                facts = Some(CarFacts {
                    code: Some(body.code.clone()),
                    ..CarFacts::default()
                });
            }
            if body.is_race() {
                description.kind = Some(CarKind::Race);
                description.variant_of = self.road_of(k).map(|r| Slot::Body(r).id());
            }
            // an arcade car is a variant of the body it copies
            if matches!(slot, Slot::Arcade(_)) {
                description.variant_of = Some(Slot::Body(k).id());
            }
        }
        // the model's tire sizes where the SPEC record left them empty
        for (axle, [width, radius]) in d.tires.iter().enumerate() {
            let t = &mut spec.tires[axle];
            t.size.width_m = t.size.width_m.or(Some(*width));
            t.radius_m = t.radius_m.or(Some(*radius));
        }
        // the identity parts: each pair file by its SHA-256
        let mut parts: Vec<Part> = files
            .iter()
            .map(|(n, b)| Part {
                role: format!("file {n}"),
                sha: sha256(b),
            })
            .collect();
        parts.sort_by(|a, b| a.role.cmp(&b.role));
        let origin = Origin {
            made_by: vec![Step {
                tool: Tool {
                    name: TOOL.into(),
                    version: Some(VERSION),
                },
                settings: Vec::new(),
            }],
            inputs,
            parts,
            found_on: vec![Found {
                disc: self.identity.clone(),
                code: slot.code(),
            }],
        };
        let car = Car {
            id,
            description,
            spec,
            rows,
            tuning: None,
            // the installer clears it when the set was not written
            engine_sound: sound.map(|(g, e)| SoundRef {
                part: engine_sound::id(crate::sound::PREFIX, crate::sound::set_of(g, e)),
                file: 0,
            }),
            visual: d.visual,
            paint_lighting: None,
            draw: None,
            facts,
            paint_swatches: None,
        };
        Ok(CarItem {
            slot,
            car,
            textures: d.textures,
            origin,
        })
    }
}

/// A car's catalog line.
pub fn car_line(car: &Car, origin: &Origin) -> CarLine {
    let s = &car.spec;
    CarLine {
        id: car.id.clone(),
        description: car.description.clone(),
        power_w: s.engine.rated.power_w,
        torque_nm: s.engine.rated.torque_nm,
        mass_kg: s.body.mass_kg,
        length_m: s.body.length_m,
        displacement_cc: s.engine.rated.displacement_cc,
        layout: s.drivetrain.layout,
        source: SourceFacts {
            edition_of: car.id.split_once('~').map(|(a, _)| a.to_string()),
            region: origin.found_on.first().and_then(|f| Region::of_serial(&f.disc)),
        },
    }
}

/// The catalog of the built cars, sorted by content ID (no course lines: GT1's courses are not built yet).
pub fn catalog(lines: Vec<CarLine>) -> Catalog {
    let mut c = Catalog {
        cars: lines,
        courses: Vec::new(),
    };
    c.cars.sort_by(|a, b| a.id.cmp(&b.id));
    c
}

#[cfg(test)]
mod maker_tests;
