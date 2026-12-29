//! GT2's car names and makers: what fills a car's description beyond the car database's numbers.
//!
//! * **Shown names** (`names`): `/.carinfoa` (US English), `/.carinfoe` (UK English), `/.carinfoj` (the Japanese
//!   edition's names, in Latin letters), one entry per car model on the disc (1,110), read through the
//!   `MenuCarInfo*` layouts (resident `800609F8`: the name after the paint swatches and codes). A leading 0x7F is the
//!   race mark the menus draw (on 80 of the 88 cars with the database's race flag, on no other); it is left out of
//!   the name.
//! * **Model and grade** (`short_names`, `grade`): `carparam/usa_unistrdb.dat` (WSDB, `MenuStrDb*` layouts), the
//!   strings a `DbCar` row's `name_str` (+0x3C, the model) and `short_str` (+0x3E, grade and year) index.
//! * **Maker** (`maker`, a maker id): the `DbCar` row's maker byte through the makers' `gt2` codes ([`MakerNames`]).
//!   The game draws makers as logos, so the byte has no text on the disc; the codes are checked against every row
//!   whose shown name starts with a maker's name (402 of 618 rows, all agree).
//! * **Year** (`year`): the row's two-digit year (+0x41, 0 none) as 1900 + it (GT2's cars run 1964 to 1999).
//! * **Kind** (`kind`): the row's race flag (+0x40; 88 rows).
//!
//! A model with no `DbCar` row (492 of 1,110) gets what the disc says about it:
//! * a **race body** (a `DbRacingModify` row's `body_id`, 432 of them): its road car's (the row's owner) maker, year,
//!   model and grade, `kind` race and `variant_of` the road car (the shop's racing modification puts the body code
//!   at garage +0x8C; the car stays the road car); no price (a body is fitted, not sold);
//! * any other model: its maker when its shown name starts with one, else when every row whose code shares its
//!   first four characters (the model family) has one maker (no family on the disc has two); `kind` race when its
//!   name carries the race mark.

use std::collections::BTreeMap;

use ovol::format::Error;
use ovol::insert::Decided;
use title_disc::disc::DiscFiles;
use ovol::models::records::car::{CarKind, Description};
use ovol::models::records::model::Names;
use ovol::models::records::value::Value;

use crate::layouts::{MenuCarColorHead, MenuCarInfoHead, MenuCarInfoIndex, MenuStrDbHead, MenuStrDbLen};
use crate::rows;

/// The shown-name files and the language each holds.
pub const CARINFO: [(&str, &str); 3] = [(".carinfoa", "en-US"), (".carinfoe", "en-GB"), (".carinfoj", "ja")];

/// The US string database (stored gzipped as `<this>.gz`), as the origins name it.
pub const STRINGS: &str = "carparam/usa_unistrdb.dat";

/// GT2's makers as the installer names them, from the `game` volume: the maker byte (`DbCar` +0x3A) to its
/// maker id (the makers' `gt2` codes; a byte no maker has: no car on the US Simulation disc uses it) and how GT2's
/// shown names spell each maker (`assets/insert/gt2.yaml` `maker_spellings`), for a model with no row.
#[derive(Clone, Debug, Default)]
pub struct MakerNames {
    /// The maker id of each byte.
    pub by_byte: BTreeMap<u8, String>,
    /// (the spelling, lowercase; the maker id), in file order.
    pub spellings: Vec<(String, String)>,
}

impl MakerNames {
    /// From what the installers take from the `game` volume.
    pub fn of(decided: &Decided) -> MakerNames {
        let by_byte = decided.makers.makers.iter().filter_map(|m| Some((m.gt2?, m.id.clone()))).collect();
        MakerNames { by_byte, spellings: decided.spellings("gt2") }
    }

    /// The maker id of maker byte `byte` (None: no maker has it).
    pub fn of_byte(&self, byte: u8) -> Option<&str> {
        self.by_byte.get(&byte).map(String::as_str)
    }

    /// A shown name's maker: the longest maker spelling its first words are.
    pub fn in_name(&self, name: &str) -> Option<&str> {
        let n = name.to_lowercase();
        self.spellings
            .iter()
            .filter(|(s, _)| n.strip_prefix(s.as_str()).is_some_and(|r| r.is_empty() || r.starts_with(' ')))
            .max_by_key(|(s, _)| s.len())
            .map(|(_, id)| id.as_str())
    }
}

/// The race mark a shown name starts with.
const RACE_MARK: char = '\u{7f}';

/// One model's entry in a `.carinfo` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// The name as stored (Latin-1), race mark included.
    pub name: String,
    /// The region hide flags (1 jpn, 2 usa, 4 other languages, 8 eng; set = hidden).
    pub region: u32,
    /// The entry's place in the file (`.carcolor` blocks are in this order).
    pub index: usize,
    /// The paint codes (one ASCII character per color).
    pub codes: String,
    /// Each color's swatch (the 16-bit color the menus draw beside its name), in the codes' order.
    pub swatches: Vec<u16>,
}

impl Info {
    /// The name with the race mark left out and the ends trimmed (None: nothing left).
    pub fn shown(&self) -> Option<String> {
        let n = self.name.trim_start_matches(RACE_MARK).trim();
        (!n.is_empty()).then(|| n.to_string())
    }

    /// The name carries the race mark.
    pub fn race_mark(&self) -> bool {
        self.name.starts_with(RACE_MARK)
    }
}

fn get(d: &[u8], o: usize, n: usize, what: &str) -> Result<Vec<u8>, Error> {
    d.get(o..o + n)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| Error(format!("{what}: short at {o:#x}")))
}

/// A `.carinfo` file's entries by car ID.
pub fn carinfo(d: &[u8]) -> Result<BTreeMap<u32, Info>, Error> {
    let head = MenuCarInfoHead::read(&get(d, 0, MenuCarInfoHead::SIZE, "carinfo")?).map_err(|e| Error(e.0))?;
    if head.magic != u32::from_le_bytes(*b"CAR\0") {
        return Err(Error("carinfo: not CAR".into()));
    }
    let mut out = BTreeMap::new();
    for i in 0..usize::from(head.count) {
        let at = MenuCarInfoHead::SIZE + MenuCarInfoIndex::SIZE * i;
        let e =
            MenuCarInfoIndex::read(&get(d, at, MenuCarInfoIndex::SIZE, "carinfo index")?).map_err(|e| Error(e.0))?;
        // swatches (u16 each), paint codes (u8 each), the length byte, then the NUL-terminated name
        let colors = e.colors as usize + 1;
        let start = e.offset as usize + 3 * colors + 1;
        let tail = d
            .get(start..)
            .ok_or_else(|| Error(format!("carinfo entry {i}: body past the end")))?;
        let end = tail
            .iter()
            .position(|c| *c == 0)
            .ok_or_else(|| Error(format!("carinfo entry {i}: name not terminated")))?;
        let name = tail[..end].iter().map(|c| char::from(*c)).collect();
        let at = e.offset as usize + 2 * colors;
        let codes = get(d, at, colors, "carinfo codes")?
            .iter()
            .map(|c| char::from(*c))
            .collect();
        let swatches = get(d, e.offset as usize, 2 * colors, "carinfo swatches")?
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        out.insert(
            e.id,
            Info {
                name,
                region: e.region,
                index: i,
                codes,
                swatches,
            },
        );
    }
    Ok(out)
}

/// The paint (color) names of every `.carinfoa` entry, by entry index: `.carcolor` (`MenuCarColor*`: an 8-byte head,
/// a u16 block offset per car in `.carinfoa` order, each block a u16 name index per color) into `.cclatain`
/// (`MenuColorName*`: u16 offsets from the start, each name Latin-1 to a NUL); ovl4 `800222D0` / `80022354` /
/// `8002239C`. `colors` is each entry's color count. An empty name stays empty (index 0 is the empty name).
pub fn paint_names(carcolor: &[u8], cclatain: &[u8], colors: &[usize]) -> Result<Vec<Vec<String>>, Error> {
    let head =
        MenuCarColorHead::read(&get(carcolor, 0, MenuCarColorHead::SIZE, ".carcolor")?).map_err(|e| Error(e.0))?;
    if (head.magic_0, head.magic_1, head.magic_2) != (0x4343, 0x4C4F, 0x3030) {
        return Err(Error(".carcolor: not CCOL00".into()));
    }
    let u16_at = |d: &[u8], o: usize, w: &str| -> Result<usize, Error> {
        let b = get(d, o, 2, w)?;
        Ok(usize::from(u16::from_le_bytes([b[0], b[1]])))
    };
    let name = |k: usize| -> Result<String, Error> {
        let o = u16_at(cclatain, 2 * k, ".cclatain")?;
        let tail = cclatain
            .get(o..)
            .ok_or_else(|| Error(format!(".cclatain name {k}: past the end")))?;
        let end = tail.iter().position(|c| *c == 0).unwrap_or(tail.len());
        Ok(tail[..end]
            .iter()
            .map(|c| char::from(*c))
            .collect::<String>()
            .trim()
            .to_string())
    };
    colors
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let block = u16_at(carcolor, MenuCarColorHead::SIZE + 2 * i, ".carcolor")?;
            (0..*n)
                .map(|j| name(u16_at(carcolor, block + 2 * j, ".carcolor")?))
                .collect()
        })
        .collect()
}

/// A WSDB string database's strings (UTF-16LE).
pub fn wsdb(d: &[u8]) -> Result<Vec<String>, Error> {
    let head = MenuStrDbHead::read(&get(d, 0, MenuStrDbHead::SIZE, "WSDB")?).map_err(|e| Error(e.0))?;
    if head.magic != u32::from_le_bytes(*b"WSDB") {
        return Err(Error("not WSDB".into()));
    }
    let mut at = MenuStrDbHead::SIZE;
    let mut out = Vec::with_capacity(usize::from(head.count));
    for i in 0..usize::from(head.count) {
        let len = MenuStrDbLen::read(&get(d, at, MenuStrDbLen::SIZE, "WSDB")?).map_err(|e| Error(e.0))?;
        let n = usize::try_from(len.len).map_err(|_| Error(format!("WSDB string {i}: length {}", len.len)))?;
        let units: Vec<u16> = get(d, at + 2, 2 * n, "WSDB")?
            .chunks(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        out.push(String::from_utf16(&units).map_err(|_| Error(format!("WSDB string {i}: not UTF-16")))?);
        at += 2 * n + 4;
    }
    Ok(out)
}

/// Everything the disc says about car names and makers.
#[derive(Default)]
pub struct CarNames {
    /// Each `.carinfo` file the disc holds: (language, entries by car ID), in [`CARINFO`] order.
    pub infos: Vec<(&'static str, BTreeMap<u32, Info>)>,
    /// The US string database's strings.
    pub strings: Vec<String>,
    /// The `.carinfo` files read, as the origins name them.
    pub files: Vec<String>,
    /// The paint names by car ID (`.carinfoa`'s entries; empty when the disc has no `.carcolor` / `.cclatain`).
    pub paints: BTreeMap<u32, Vec<String>>,
    /// The paint name files read, as the origins name them.
    pub paint_files: Vec<String>,
    /// The makers' bytes and spellings.
    pub makers: MakerNames,
}

impl CarNames {
    /// Reads the names from a disc's files: the `.carinfo` files there are, and the US string database; `makers` name
    /// the makers.
    pub fn open(disc: &dyn DiscFiles, makers: MakerNames) -> Result<CarNames, Error> {
        let mut n = CarNames { makers, ..CarNames::default() };
        for (f, lang) in CARINFO {
            if let Some(d) = disc.file(f) {
                n.infos
                    .push((lang, carinfo(&d).map_err(|e| Error(format!("{f}: {}", e.0)))?));
                n.files.push(f.to_string());
            }
        }
        if n.infos.is_empty() {
            return Err(Error(".carinfoa: not in this image".into()));
        }
        if let (Some((_, a)), Some(cc), Some(cl)) = (n.infos.first(), disc.file(".carcolor"), disc.file(".cclatain")) {
            let mut by_index: Vec<(u32, usize)> = a.iter().map(|(k, i)| (*k, i.index)).collect();
            by_index.sort_by_key(|x| x.1);
            let colors: Vec<usize> = by_index.iter().map(|(k, _)| a[k].codes.len()).collect();
            let names = paint_names(&cc, &cl, &colors)?;
            n.paints = by_index.iter().map(|(k, _)| *k).zip(names).collect();
            n.paint_files = vec![".carcolor".into(), ".cclatain".into()];
        }
        let gz = format!("{STRINGS}.gz");
        let d = disc.file(&gz).ok_or_else(|| Error(format!("{gz}: not in this image")))?;
        n.strings = wsdb(&crate::gz::maybe_gunzip(d)?).map_err(|e| Error(format!("{STRINGS}: {}", e.0)))?;
        Ok(n)
    }

    /// A model's shown names, by language (US English first), each only where the file has a name.
    pub fn names(&self, key: u32) -> Names {
        self.infos
            .iter()
            .filter_map(|(lang, m)| Some((lang.to_string(), m.get(&key)?.shown()?)))
            .collect()
    }

    /// The US English entry (else the first file's).
    pub fn info(&self, key: u32) -> Option<&Info> {
        self.infos.iter().find_map(|(_, m)| m.get(&key))
    }

    fn string(&self, v: Option<&Value>) -> Option<String> {
        let Some(Value::Int(i)) = v else { return None };
        let s = self.strings.get(usize::try_from(*i).ok()?)?.trim();
        (!s.is_empty()).then(|| s.to_string())
    }
}

impl CarNames {
    /// The color chip of each of a drawn car's `paints` (A4): the swatch the menus draw beside the entry's color of
    /// the paint's letter ([`CarNames::name_paints`] sets it). None when a paint has no entry.
    pub fn paint_swatches(&self, key: u32, paints: &[ovol::models::records::car::Paint]) -> Option<Vec<[u8; 3]>> {
        let info = self.infos.first()?.1.get(&key)?;
        let of = |p: &ovol::models::records::car::Paint| {
            let at = info.codes.chars().position(|c| !p.code.is_empty() && p.code.chars().eq([c]))?;
            let c = *info.swatches.get(at)?;
            let x = |v: u16| ((v << 3) | (v >> 2)) as u8;
            Some([x(c & 31), x((c >> 5) & 31), x((c >> 10) & 31)])
        };
        paints.iter().map(of).collect()
    }

    /// Names a drawn car's paints (`visual.paints`, paint `p` named `paint p (<code>)` by the drawing) from the
    /// disc's paint names, where the paint's code is the entry's code `p` and the name is not empty, and gives each
    /// its code letter (`Paint.code`, item version 13). A one-paint drawing has no letter in its name: it takes the
    /// entry's when the entry has one color too. Returns how many were named.
    pub fn name_paints(&self, key: u32, paints: &mut [ovol::models::records::car::Paint]) -> usize {
        let (Some(names), Some(info)) = (self.paints.get(&key), self.infos.first().and_then(|(_, m)| m.get(&key)))
        else {
            return 0;
        };
        let mut n = 0;
        let one = paints.len() == 1 && info.codes.chars().count() == 1;
        for (p, paint) in paints.iter_mut().enumerate() {
            let (Some(name), Some(code)) = (names.get(p), info.codes.chars().nth(p)) else {
                continue;
            };
            if paint.name != format!("paint {p} ({code})") && !(one && paint.name == "paint 0") {
                continue;
            }
            paint.code = code.to_string();
            if !name.is_empty() {
                paint.name = name.clone();
                n += 1;
            }
        }
        n
    }
}

fn int(title: &BTreeMap<String, Value>, field: &str) -> Option<i64> {
    match title.get(&format!("cardb.db_car.{field}")) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    }
}

/// What a `DbCar` row's title values say (the fill's `title.cardb.db_car.*`, stored without `title.`): maker, model, grade, year, kind.
fn from_row(names: &CarNames, title: &BTreeMap<String, Value>, d: &mut Description) {
    d.maker = int(title, "maker")
        .and_then(|m| names.makers.of_byte(u8::try_from(m).ok()?))
        .map(str::to_string);
    d.short_names = names
        .string(title.get("cardb.db_car.name_str"))
        .map(|s| vec![("en-US".to_string(), s)]);
    d.grade = names
        .string(title.get("cardb.db_car.short_str"))
        .map(|s| vec![("en-US".to_string(), s)]);
    d.year = int(title, "year")
        .filter(|y| *y != 0)
        .and_then(|y| u16::try_from(1900 + y).ok());
    d.kind = int(title, "upgrades_flag").map(|f| if f == 0 { CarKind::Road } else { CarKind::Race });
}

/// Where a model's maker came from, for the install's counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MakerFrom {
    /// Its own `DbCar` row.
    Row,
    /// Its road car's row (a race body).
    RoadCar,
    /// Its shown name.
    Name,
    /// Its model family's rows.
    Family,
    /// Nothing on the disc says.
    None,
}

/// Fills `d` with the names and what the rows say for model `code`: `title` is its own row's fill (empty when it
/// has no row), `body_of` the road car's code and row fill for a race body with no row of its own. `family` gives the one
/// maker of the rows sharing a code's first four characters, if they agree. Returns where the maker came from and
/// whether the string database was read.
pub fn describe(
    names: &CarNames,
    code: &str,
    title: &BTreeMap<String, Value>,
    body_of: Option<(&str, &BTreeMap<String, Value>)>,
    family: &dyn Fn(&str) -> Option<String>,
    d: &mut Description,
) -> (MakerFrom, bool) {
    let Some(key) = rows::car_key(code) else {
        return (MakerFrom::None, false);
    };
    d.names = names.names(key);
    let info = names.info(key);
    if !title.is_empty() {
        from_row(names, title, d);
        let from = if d.maker.is_some() {
            MakerFrom::Row
        } else {
            MakerFrom::None
        };
        return (from, true);
    }
    if let Some((road, s)) = body_of {
        from_row(names, s, d);
        d.kind = Some(CarKind::Race);
        d.variant_of = Some(format!("gt2-{road}"));
        let from = if d.maker.is_some() {
            MakerFrom::RoadCar
        } else {
            MakerFrom::None
        };
        return (from, true);
    }
    if info.is_some_and(Info::race_mark) {
        d.kind = Some(CarKind::Race);
    }
    if let Some(m) = info.and_then(Info::shown).as_deref().and_then(|n| names.makers.in_name(n)) {
        d.maker = Some(m.to_string());
        return (MakerFrom::Name, false);
    }
    match family(code) {
        Some(m) => {
            d.maker = Some(m);
            (MakerFrom::Family, false)
        }
        None => (MakerFrom::None, false),
    }
}

#[cfg(test)]
mod tests;
