//! GT4's game volumes read from a disc, in place: `GT4.VOL` (first layer) and `GT4L1.VOL` (second layer) and their
//! members by volume and path (`GT4.VOL/specdb/GT4_US2560/GENERIC_CAR.dbt`, `GT4L1.VOL/<path>`), beside the disc's
//! other files by their ISO names (`SCUS_973.28`, `CORE.GT4`). Member bytes are as stored: a compressed member keeps
//! its `C5 EE F7 FF` header and deflate stream; [`unpack`] gives its contents.
//!
//! The volume's real table of contents ("RoFS"; the earlier port's reader `gt4-peek` `vol.rs`; checked
//! on the NTSC-U disc). The GT3-style header at the volume start is a decoy and is not read.
//! * At page 0x2159 (x 0x800) on the retail disc; the Online Public Beta, and the Spec II mod built on it, have it at
//!   page 0x22B7, so a volume without one at 0x2159 is searched for it ([`toc_page`]). A 0x40-byte header:
//!   `AD 90 B9 AC` (the encrypted form), u16 1, u16 3, u32 the compressed ToC length, u32 the pages header and ToC take, u16 page size, u16 ToC page count.
//! * At +0x40: count + 1 u32 offsets (from the header) of the compressed ToC pages, word `i` stored XOR
//!   `(i + 1) * 0x14AC327A` (wrapping).
//! * A ToC page: raw deflate to one page, every byte then XOR 0x55. A B-tree node: i16 at 0 (nonzero: an index
//!   page, skipped), u16 at 2 twice the entry count; entry `k`'s slot at `page size - 8 (k + 1)`: u16 key offset,
//!   key length, value offset, value length.
//! * Key: u32 big-endian parent node, then the name. Value: u8 kind; 0 a directory (u32 node), 1 a file (u32 page,
//!   u32 mtime, u32 size), 2 a compressed file (u32 page, u32 mtime, u32 stored size, u32 size). The root is node 1.
//! * A file's bytes start at page `the header's page + header pages + page`.

use std::collections::{BTreeMap, HashMap};

use ovol::format::Error;
use title_disc::disc::DiscFiles;

/// The volumes, by layer.
pub const VOLS: [&str; 2] = ["GT4.VOL", "GT4L1.VOL"];
/// The ToC header's page in a retail volume.
pub const TOC_PAGE: u64 = 0x2159;
/// Pages at a volume's start searched for a ToC header that is not at [`TOC_PAGE`] (64 MiB).
const TOC_SEARCH: u64 = 0x8000;
/// The encrypted ToC's magic.
pub const MAGIC: [u8; 4] = [0xAD, 0x90, 0xB9, 0xAC];
/// The key of the ToC page offsets.
pub const OFFSET_KEY: u32 = 0x14AC_327A;
/// The key of an inflated ToC page.
pub const PAGE_KEY: u8 = 0x55;
/// A compressed member's first four bytes.
pub const PACKED: [u8; 4] = [0xC5, 0xEE, 0xF7, 0xFF];

/// One member: where it sits in its volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its volume ([`VOLS`] index).
    pub vol: usize,
    /// Its page (counted from the ToC's end).
    pub page: u32,
    /// Byte offset in the volume.
    pub offset: u64,
    /// Stored bytes.
    pub stored: u64,
    /// Its size (inflated, for a compressed member).
    pub size: u64,
    /// The ToC's time stamp.
    pub mtime: u32,
    /// Stored compressed (`C5 EE F7 FF`).
    pub packed: bool,
}

/// A volume's ToC as stored (header, offsets, compressed pages), as a pseudo member `vol/<volume>.toc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toc {
    /// Its volume ([`VOLS`] index).
    pub vol: usize,
    /// Byte offset in the volume.
    pub offset: u64,
    /// Its length (to the last page's end).
    pub len: u64,
}

/// A GT4 disc: the volumes' members and the disc's other files.
pub struct Gt4Disc<'a> {
    disc: &'a dyn DiscFiles,
    /// Members by `<volume>/<path>`, sorted.
    pub members: BTreeMap<String, Member>,
    /// Directory paths by `<volume>/<path>`, sorted.
    pub dirs: Vec<String>,
    /// The ToCs by `vol/<volume>.toc`.
    pub tocs: BTreeMap<String, Toc>,
}

fn u16le(b: &[u8], o: usize) -> Result<u16, Error> {
    b.get(o..o + 2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(|| Error(format!("offset {o:#x} past the end")))
}

fn u32le(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("offset {o:#x} past the end")))
}

fn read(disc: &dyn DiscFiles, vol: &str, off: u64, len: usize) -> Result<Vec<u8>, Error> {
    let b = disc
        .range(vol, off, len)
        .ok_or_else(|| Error(format!("{vol}: not in this image")))?;
    if b.len() != len {
        return Err(Error(format!("{vol}: {len} bytes at {off} run past its end")));
    }
    Ok(b)
}

/// Raw inflate. GT4's streams may end without a final block (sync-flushed): the bytes made before the input runs
/// out are the result; callers check the length.
pub fn inflate_raw(src: &[u8]) -> Result<Vec<u8>, Error> {
    use miniz_oxide::inflate::stream::{InflateState, inflate as step};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    let mut st = InflateState::new_boxed(DataFormat::Raw);
    let mut input = src;
    let mut out = Vec::with_capacity(src.len() * 3);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let r = step(&mut st, input, &mut buf, MZFlush::None);
        input = &input[r.bytes_consumed..];
        out.extend_from_slice(&buf[..r.bytes_written]);
        match r.status {
            Ok(MZStatus::StreamEnd) => break,
            _ if r.bytes_consumed == 0 && r.bytes_written == 0 => {
                if input.is_empty() {
                    break;
                }
                return Err(Error(format!(
                    "inflate stopped ({:?}) with {} bytes left",
                    r.status,
                    input.len()
                )));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A compressed member's contents (`C5 EE F7 FF`, the negated size, raw deflate; the size checked); any other
/// member as is.
pub fn unpack(stored: &[u8]) -> Result<Vec<u8>, Error> {
    if stored.get(..4) != Some(&PACKED) {
        return Ok(stored.to_vec());
    }
    let size = u32le(stored, 4)?.wrapping_neg() as usize;
    let out = inflate_raw(&stored[8..])?;
    if out.len() != size {
        return Err(Error(format!(
            "compressed member: inflated {} bytes, its header says {size}",
            out.len()
        )));
    }
    Ok(out)
}

/// One ToC entry: (parent node, name, value).
type Entry<'p> = (u32, String, &'p [u8]);

/// One ToC entry page's entries (none for an index page).
fn page_entries(p: &[u8]) -> Result<Vec<Entry<'_>>, Error> {
    if u16le(p, 0)? != 0 {
        return Ok(Vec::new());
    }
    let n = usize::from(u16le(p, 2)?) / 2;
    let mut v = Vec::with_capacity(n);
    for k in 0..n {
        let s = p
            .len()
            .checked_sub(8 * (k + 1))
            .filter(|s| *s >= 12)
            .ok_or_else(|| Error("ToC page: too many entries".into()))?;
        let (ko, kl) = (usize::from(u16le(p, s)?), usize::from(u16le(p, s + 2)?));
        let (vo, vl) = (usize::from(u16le(p, s + 4)?), usize::from(u16le(p, s + 6)?));
        let key = p
            .get(ko..ko + kl)
            .ok_or_else(|| Error(format!("ToC entry {k}: key outside the page")))?;
        let val = p
            .get(vo..vo + vl)
            .ok_or_else(|| Error(format!("ToC entry {k}: value outside the page")))?;
        if key.len() < 4 || val.is_empty() {
            return Err(Error(format!("ToC entry {k}: short key or value")));
        }
        let parent = u32::from_be_bytes([key[0], key[1], key[2], key[3]]);
        v.push((parent, key[4..].iter().map(|&c| char::from(c)).collect(), val));
    }
    Ok(v)
}

/// Whether `h` starts a real ToC header: the magic, u16 1, u16 3, a page size of 0x800 and at least one page (the
/// decoy at a volume's start has the magic with 2, 2).
fn is_toc(h: &[u8]) -> bool {
    h.get(..8) == Some(&[MAGIC[0], MAGIC[1], MAGIC[2], MAGIC[3], 1, 0, 3, 0])
        && h.get(0x10..0x12) == Some(&[0x00, 0x08])
        && h.get(0x12..0x14).is_some_and(|n| n != [0, 0])
}

/// The page of volume `vol`'s ToC header: [`TOC_PAGE`], else the first page of its start ([`TOC_SEARCH`]) that has
/// one.
pub fn toc_page(disc: &dyn DiscFiles, vol: &str) -> Result<u64, Error> {
    const STEP: u64 = 0x400;
    let some = |page: u64, n: u64| disc.range(vol, page * 0x800, (n * 0x800) as usize).unwrap_or_default();
    if is_toc(&some(TOC_PAGE, 1)) {
        return Ok(TOC_PAGE);
    }
    for at in (0..TOC_SEARCH).step_by(STEP as usize) {
        let b = some(at, STEP);
        if let Some(k) = b.chunks(0x800).position(is_toc) {
            return Ok(at + k as u64);
        }
        if b.len() < (STEP * 0x800) as usize {
            break;
        }
    }
    Err(Error(format!("{vol}: no table of contents found")))
}

/// Reads one volume's ToC into `members` and `dirs` (paths prefixed `<volume>/`).
fn open_vol(
    disc: &dyn DiscFiles,
    vi: usize,
    members: &mut BTreeMap<String, Member>,
    dirs: &mut Vec<String>,
) -> Result<Toc, Error> {
    let vol = VOLS[vi];
    let vol_size = disc
        .size(vol)
        .ok_or_else(|| Error(format!("{vol}: not in this image")))?;
    let toc_at = toc_page(disc, vol)?;
    let at = toc_at * 0x800;
    let h = read(disc, vol, at, 0x40)?;
    let header_pages = u64::from(u32le(&h, 0x0C)?);
    let page_size = usize::from(u16le(&h, 0x10)?);
    let npages = usize::from(u16le(&h, 0x12)?);
    if page_size < 64 || npages == 0 {
        return Err(Error(format!("{vol}: ToC page size {page_size}, {npages} pages")));
    }
    let raw = read(disc, vol, at + 0x40, 4 * (npages + 1))?;
    let offs: Vec<usize> = (0..=npages)
        .map(|i| Ok((u32le(&raw, 4 * i)? ^ OFFSET_KEY.wrapping_mul(i as u32 + 1)) as usize))
        .collect::<Result<_, Error>>()?;
    let toc_len = offs[npages];
    if offs.windows(2).any(|w| w[0] > w[1]) || offs[0] < 0x40 + 4 * (npages + 1) || toc_len > 64 << 20 {
        return Err(Error(format!("{vol}: ToC page offsets out of order or too large")));
    }
    let toc = read(disc, vol, at, toc_len)?;
    let data_at = (toc_at + header_pages) * page_size as u64;
    if (toc_len as u64).div_ceil(page_size as u64) > header_pages {
        return Err(Error(format!("{vol}: the ToC runs past its {header_pages} pages")));
    }
    // (parent, name, kind and fields)
    let mut dir_of: HashMap<u32, (u32, String)> = HashMap::new();
    let mut files = Vec::new();
    for i in 0..npages {
        let mut p =
            inflate_raw(&toc[offs[i]..offs[i + 1]]).map_err(|e| Error(format!("{vol}: ToC page {i}: {}", e.0)))?;
        if p.len() != page_size {
            return Err(Error(format!(
                "{vol}: ToC page {i}: {} bytes, page size {page_size}",
                p.len()
            )));
        }
        p.iter_mut().for_each(|x| *x ^= PAGE_KEY);
        for (parent, name, val) in page_entries(&p).map_err(|e| Error(format!("{vol}: page {i}: {}", e.0)))? {
            match val[0] {
                0 => {
                    if dir_of.insert(u32le(val, 1)?, (parent, name.clone())).is_some() {
                        return Err(Error(format!("{vol}: directory node of {name:?} listed twice")));
                    }
                }
                1 => {
                    let size = u64::from(u32le(val, 9)?);
                    files.push((parent, name, u32le(val, 1)?, u32le(val, 5)?, size, size, false));
                }
                2 => {
                    let (stored, size) = (u64::from(u32le(val, 9)?), u64::from(u32le(val, 13)?));
                    files.push((parent, name, u32le(val, 1)?, u32le(val, 5)?, stored, size, true));
                }
                t => return Err(Error(format!("{vol}: {name:?}: node kind {t}"))),
            }
        }
    }
    let path_of = |mut id: u32| -> Result<String, Error> {
        let mut parts = Vec::new();
        while id > 1 {
            let (p, n) = dir_of
                .get(&id)
                .ok_or_else(|| Error(format!("{vol}: directory node {id} has no entry")))?;
            if n == "." {
                break;
            }
            if parts.len() >= 64 {
                return Err(Error(format!("{vol}: directories nest deeper than 64")));
            }
            parts.push(n.as_str());
            id = *p;
        }
        parts.reverse();
        Ok(parts.join("/"))
    };
    for (&id, (_, n)) in &dir_of {
        if n != "." {
            dirs.push(format!("{vol}/{}", path_of(id)?));
        }
    }
    for (parent, name, page, mtime, stored, size, packed) in files {
        let d = path_of(parent)?;
        let path = if d.is_empty() {
            format!("{vol}/{name}")
        } else {
            format!("{vol}/{d}/{name}")
        };
        let offset = data_at + u64::from(page) * page_size as u64;
        if offset + stored > vol_size {
            return Err(Error(format!("{path}: {stored} bytes at {offset} run past the volume")));
        }
        if packed && stored < 8 {
            return Err(Error(format!("{path}: compressed in {stored} bytes")));
        }
        let m = Member {
            vol: vi,
            page,
            offset,
            stored,
            size,
            mtime,
            packed,
        };
        if members.insert(path.clone(), m).is_some() {
            return Err(Error(format!("{path}: listed twice")));
        }
    }
    Ok(Toc {
        vol: vi,
        offset: at,
        len: toc_len as u64,
    })
}

impl<'a> Gt4Disc<'a> {
    /// Reads the ToC of `GT4.VOL` (required) and of `GT4L1.VOL` (when the disc has it) from `disc`.
    pub fn open(disc: &'a dyn DiscFiles) -> Result<Gt4Disc<'a>, Error> {
        let mut members = BTreeMap::new();
        let mut dirs = Vec::new();
        let mut tocs = BTreeMap::new();
        for (vi, vol) in VOLS.iter().enumerate() {
            if vi > 0 && disc.size(vol).is_none() {
                continue;
            }
            let t = open_vol(disc, vi, &mut members, &mut dirs)?;
            tocs.insert(format!("vol/{vol}.toc"), t);
        }
        dirs.sort();
        Ok(Gt4Disc {
            disc,
            members,
            dirs,
            tocs,
        })
    }

    /// (volume, offset, stored length) of a member or ToC.
    fn place(&self, path: &str) -> Option<(&'static str, u64, u64)> {
        if let Some(m) = self.members.get(path) {
            return Some((VOLS[m.vol], m.offset, m.stored));
        }
        self.tocs.get(path).map(|t| (VOLS[t.vol], t.offset, t.len))
    }

    /// A member's contents: a compressed member inflated (checked against its ToC size), any other file as stored.
    pub fn contents(&self, path: &str) -> Result<Vec<u8>, Error> {
        let b = self
            .file(path)
            .ok_or_else(|| Error(format!("{path}: not in this image")))?;
        match self.members.get(path) {
            Some(m) if m.packed => {
                let out = unpack(&b).map_err(|e| Error(format!("{path}: {}", e.0)))?;
                if out.len() as u64 != m.size || b.get(..4) != Some(&PACKED) {
                    return Err(Error(format!(
                        "{path}: {} bytes inflated, the ToC says {}",
                        out.len(),
                        m.size
                    )));
                }
                Ok(out)
            }
            _ => Ok(b),
        }
    }

    /// Whether `path` is one of the disc's own files (not a volume or a member).
    fn on_disc(&self, path: &str) -> bool {
        !VOLS.contains(&path) && self.place(path).is_none()
    }
}

impl DiscFiles for Gt4Disc<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        match self.place(path) {
            Some((vol, off, len)) => self.disc.range(vol, off, usize::try_from(len).ok()?),
            None if self.on_disc(path) => self.disc.file(path),
            None => None,
        }
    }
    fn paths(&self) -> Vec<String> {
        let mut p: Vec<String> = self.members.keys().chain(self.tocs.keys()).cloned().collect();
        p.extend(self.disc.paths().into_iter().filter(|x| !VOLS.contains(&x.as_str())));
        p.sort();
        p
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        match self.place(path) {
            Some((vol, start, size)) => {
                let a = off.min(size);
                let n = (len as u64).min(size - a) as usize;
                self.disc.range(vol, start + a, n)
            }
            None if self.on_disc(path) => self.disc.range(path, off, len),
            None => None,
        }
    }
    fn size(&self, path: &str) -> Option<u64> {
        match self.place(path) {
            Some((_, _, size)) => Some(size),
            None if self.on_disc(path) => self.disc.size(path),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests;
