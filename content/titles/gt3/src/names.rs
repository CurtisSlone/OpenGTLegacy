//! GT3's own course names, read from the disc:
//!
//! * the database's course table (paramdb table 34, 16-byte rows: +0x00 the row's label id, the course file's name;
//!   +0x08 the surface; +0x0A the label in paramstr; +0x0C the shown name in paramunistr, `-` = hidden), from the US
//!   database first, then the European and the base ones;
//! * the Arcade course menu's text per menu language (`menu/<LANG>/arcade1.pmb`, page `ar/select_course`, the text
//!   elements `<code>_doc`;facts only).
//!
//! US English is the database's name, else the Arcade menu's US text; the other languages are the Arcade menu's.
//! Texts are in the game's encoding: ASCII, `{0x80 + N, c}` an ISO-8859-N character (N = 1 on the disc), EUC-JP
//! pairs (kana, full-width digits and the punctuation here; a text with a kanji is not decoded and not stored).

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;
use ovol::models::records::model::Names;

use crate::rows;

/// The database's course table.
pub const COURSE_TABLE: usize = 34;

/// The databases in the order a course's name is looked up: (paramdb, label index, label strings, shown strings).
pub const DATABASES: [[&str; 4]; 3] = [
    [
        "database/paramdb_us.db",
        "database/.id_db_idx_us.db",
        "database/.id_db_str_us.db",
        "database/paramunistr_us.db",
    ],
    [
        "database/paramdb_eu.db",
        "database/.id_db_idx_eu.db",
        "database/.id_db_str_eu.db",
        "database/paramunistr_eu.db",
    ],
    [
        "database/paramdb.db",
        "database/.id_db_idx.db",
        "database/.id_db_str.db",
        "database/paramunistr.db",
    ],
];

/// The Arcade menu's languages: (menu folder, language tag).
pub const MENU_LANGS: [(&str, &str); 7] = [
    ("US", "en-US"),
    ("BR", "en-GB"),
    ("FR", "fr"),
    ("GR", "de"),
    ("IT", "it"),
    ("SP", "es"),
    ("JP", "ja"),
];

/// The Arcade course menu's page.
pub const MENU_PAGE: &str = "ar/select_course";

/// Decodes a game text; None when a character cannot be decoded (a kanji, an ISO-8859 part other than 1, a cut
/// pair). Trimmed.
pub fn decode(b: &[u8]) -> Option<String> {
    let mut s = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c < 0x80 {
            s.push(char::from(c));
            i += 1;
            continue;
        }
        let d = *b.get(i + 1)?;
        let ch = match c {
            0x81 => Some(char::from(d)),
            0xA1..=0xFE => match (c, d) {
                (0xA1, 0xA1) => Some('\u{3000}'),
                (0xA1, 0xA6) => Some('\u{30FB}'),
                (0xA1, 0xBC) => Some('\u{30FC}'),
                (0xA1, 0xC6) => Some('\u{2018}'),
                (0xA1, 0xC7) => Some('\u{2019}'),
                (0xA3, 0xB0..=0xFA) => char::from_u32(0xFF10 + u32::from(d - 0xB0)),
                (0xA4, 0xA1..=0xF3) => char::from_u32(0x3041 + u32::from(d - 0xA1)),
                (0xA5, 0xA1..=0xF6) => char::from_u32(0x30A1 + u32::from(d - 0xA1)),
                _ => None,
            },
            _ => None,
        };
        s.push(ch?);
        i += 2;
    }
    Some(s.trim().to_string())
}

fn u16_at(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o + 2).map(|x| usize::from(u16::from_le_bytes([x[0], x[1]])))
}

fn u32_at(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
}

fn cstr(b: &[u8], o: usize) -> Option<&[u8]> {
    let s = b.get(o..)?;
    Some(&s[..s.iter().position(|&x| x == 0)?])
}

/// An `STDB` string file's strings (`STDB`, u32 count, u32 length mode, u32 file size, u32 offsets; each string a
/// u16 length, the bytes, a NUL).
pub fn stdb(d: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    if d.get(..4) != Some(b"STDB") {
        return Err(Error("STDB: not a string file".into()));
    }
    let n = u32_at(d, 4).ok_or_else(|| Error("STDB: short".into()))?;
    (0..n)
        .map(|i| {
            let o = u32_at(d, 16 + 4 * i).ok_or_else(|| Error(format!("STDB: no offset {i}")))?;
            let l = u16_at(d, o).ok_or_else(|| Error(format!("STDB: string {i} past the end")))?;
            let body = d
                .get(o + 2..o + 2 + l)
                .ok_or_else(|| Error(format!("STDB: string {i} past the end")))?;
            Ok(body[..body.iter().position(|&b| b == 0).unwrap_or(body.len())].to_vec())
        })
        .collect()
}

/// One database's course rows: the course file's name -> the shown name's bytes (the first row of a name).
pub fn course_rows(
    paramdb: &[u8],
    idx: &[u8],
    strings: &[u8],
    unistr: &[u8],
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let labels = rows::labels(idx, strings)?;
    let shown = stdb(unistr)?;
    let tabs = rows::tables(paramdb)?;
    let (_, size, b) = tabs
        .get(COURSE_TABLE)
        .copied()
        .ok_or_else(|| Error(format!("paramdb: no table {COURSE_TABLE}")))?;
    if size < 16 {
        return Err(Error(format!("paramdb table {COURSE_TABLE}: rows of {size} bytes")));
    }
    let mut out = BTreeMap::new();
    for r in b.chunks_exact(size) {
        let id = u64::from_le_bytes([r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7]]);
        let (Some(label), Some(text)) = (labels.get(&id), u16_at(r, 12).and_then(|s| shown.get(s))) else {
            continue;
        };
        out.entry(label.clone()).or_insert_with(|| text.clone());
    }
    Ok(out)
}

/// The text elements of a `.pmb` page's layers: (element name, text bytes). Names are 64-byte fields.
pub fn pmb_texts(b: &[u8], page: &str) -> Option<Vec<(String, Vec<u8>)>> {
    const N: usize = 64;
    const MOST: usize = 100_000;
    let (np, pt) = (u32_at(b, 0)?, u32_at(b, 4)?);
    let mut out = Vec::new();
    for p in 0..np.min(MOST) {
        let po = u32_at(b, pt + 4 * p)?;
        if cstr(b, po)? != page.as_bytes() {
            continue;
        }
        let (nl, lp) = (u32_at(b, po + N + 8)?, u32_at(b, po + N + 12)?);
        for k in 0..nl.min(MOST) {
            let lo = u32_at(b, lp + 4 * k)?;
            for (cnt, lst) in [
                (u32_at(b, lo + N)?, u32_at(b, lo + N + 4)?),
                (u32_at(b, lo + N + 8)?, u32_at(b, lo + N + 12)?),
            ] {
                for j in 0..cnt.min(MOST) {
                    let eo = u32_at(b, lst + 4 * j)?;
                    let ty = u16_at(b, eo + N)?;
                    let ts = u32_at(b, eo + N + 0x28)?;
                    if ty & 4 == 0 || ts == 0 {
                        continue;
                    }
                    let to = u32_at(b, ts + 8)?;
                    if to == 0 {
                        continue;
                    }
                    out.push((
                        String::from_utf8_lossy(cstr(b, eo)?).into_owned(),
                        cstr(b, to)?.to_vec(),
                    ));
                }
            }
        }
    }
    Some(out)
}

/// A database's four files ([`DATABASES`] entry).
pub type DbFiles = [&'static str; 4];

/// A text table: the course file's name -> the text's bytes as stored.
pub type Texts = BTreeMap<String, Vec<u8>>;

/// GT3's course names as the disc gives them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CourseNames {
    /// Per database read (lookup order): its [`DATABASES`] entry, and the course file's name -> its shown name's
    /// bytes.
    pub rows: Vec<(DbFiles, Texts)>,
    /// Per menu language tag, the course file's name -> its Arcade menu text's bytes.
    pub menu: Vec<(String, Texts)>,
    /// What could not be read, one line each.
    pub notes: Vec<String>,
}

impl CourseNames {
    /// Reads the databases and Arcade menus the disc holds (`files` serves gzip members inflated). A database or
    /// menu missing or unreadable is noted and skipped.
    pub fn read(files: &dyn DiscFiles) -> CourseNames {
        let mut n = CourseNames::default();
        for [db, idx, st, us] in DATABASES {
            let got = [db, idx, st, us].map(|p| files.file(p));
            match got {
                [Some(a), Some(b), Some(c), Some(d)] => match course_rows(&a, &b, &c, &d) {
                    Ok(r) => n.rows.push(([db, idx, st, us], r)),
                    Err(e) => n.notes.push(format!("{db}: {}", e.0)),
                },
                _ => n.notes.push(format!("{db}: not in this image with its string files")),
            }
        }
        for (dir, lang) in MENU_LANGS {
            let p = format!("menu/{dir}/arcade1.pmb");
            let Some(b) = files.file(&p) else {
                n.notes.push(format!("{p}: not in this image"));
                continue;
            };
            match pmb_texts(&b, MENU_PAGE) {
                Some(t) => {
                    let m = t
                        .into_iter()
                        .filter_map(|(e, x)| Some((e.strip_suffix("_doc")?.to_string(), x)))
                        .collect();
                    n.menu.push((lang.to_string(), m));
                }
                None => n.notes.push(format!("{p}: page {MENU_PAGE} not read")),
            }
        }
        n
    }

    /// The database's shown name of course file `code` (the first database with a shown row; `-` is hidden), with
    /// the database's files.
    pub fn database_name(&self, code: &str) -> Option<(String, DbFiles)> {
        self.rows
            .iter()
            .filter_map(|(f, r)| r.get(code).and_then(|b| decode(b)).map(|s| (s, *f)))
            .find(|(s, _)| !s.is_empty() && s != "-")
    }

    /// The disc files course file `code`'s [`CourseNames::names`] came from: the database's four files, then each
    /// Arcade menu that named it.
    pub fn sources(&self, code: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some((_, f)) = self.database_name(code) {
            out.extend(f.iter().map(|x| x.to_string()));
        }
        for (dir, lang) in MENU_LANGS {
            if self.menu_name(code, lang).is_some() {
                out.push(format!("menu/{dir}/arcade1.pmb"));
            }
        }
        out
    }

    /// The Arcade menu's text of course file `code` in language `lang`.
    pub fn menu_name(&self, code: &str, lang: &str) -> Option<String> {
        let (_, m) = self.menu.iter().find(|(l, _)| l == lang)?;
        decode(m.get(code)?).filter(|s| !s.is_empty() && s != "-")
    }

    /// Course file `code`'s names: US English from the database (else the Arcade menu's US text), then every other
    /// Arcade menu language that names it and decodes.
    pub fn names(&self, code: &str) -> Names {
        let mut out = Names::new();
        if let Some(us) = self
            .database_name(code)
            .map(|(s, _)| s)
            .or_else(|| self.menu_name(code, "en-US"))
        {
            out.push(("en-US".to_string(), us));
        }
        for (_, lang) in MENU_LANGS.iter().skip(1) {
            if let Some(t) = self.menu_name(code, lang) {
                out.push((lang.to_string(), t));
            }
        }
        out
    }
}

/// The course file a course file runs in reverse: `r_<code>` -> `<code>` when `codes` holds it (the database names
/// the pair "<name>" and "<name> II"; the Arcade menu's British text "<name> (R)").
pub fn reverse_of(code: &str, codes: &[String]) -> Option<String> {
    let f = code.strip_prefix("r_")?;
    codes.iter().any(|c| c == f).then(|| f.to_string())
}

#[cfg(test)]
mod tests;
