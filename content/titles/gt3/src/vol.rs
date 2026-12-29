//! GT3's game volume `GT3.VOL` read from a disc, in place: its members by their volume paths
//! (`database/paramdb_eu.db`, `courses/EU/montecarlo`), beside the disc's other files by their ISO names
//! (`CORE.GT3`, `SCES_502.94`). Member bytes are as stored: a gzip member is its gzip stream (header to trailer,
//! the sector padding after it cut); [`inflate`] gives its contents, and [`Inflated`] serves the whole disc that way.
//!
//! The layout (checked on the PAL disc):
//! * 0x00 `AD 90 B9 AC`, u16 2, u16 2, u32 the name table's end, u32 its start, u32 unknown; the root directory
//!   record at 0x14.
//! * A directory record: u32 name offset | flags << 24 (flag bit 0: directory), u32 child count, then the children's
//!   record offsets (from the volume start). Child 0 is the parent and is skipped.
//! * A file record: u32 name offset | flags << 24 (flag 0x02: a gzip member), u32 sector (x 2048), u32 size (the
//!   inflated size for a gzip member).
//! * Names end with 0xFF and are stored inverted (each byte XOR 0xFF).
//! * A member runs from its sector to the next member's sector (or the volume end); a plain member is its `size`
//!   bytes of that, a gzip member its stream (found from its trailer: the inflated size, then zero padding; by
//!   inflating when the size is 0).

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;

/// The volume's file on the disc.
pub const VOL: &str = "GT3.VOL";
/// The volume's first four bytes.
pub const MAGIC: [u8; 4] = [0xAD, 0x90, 0xB9, 0xAC];
/// The volume's header (directory and names) as a pseudo member, bytes 0 to the name table's end.
pub const HEADER: &str = "vol/header";
const SECTOR: u64 = 2048;
/// Flag bit of a gzip member.
pub const GZIP: u8 = 2;

/// One member: where it sits in `GT3.VOL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its record's offset in the header.
    pub record: u32,
    /// The record's flags (bit 1: gzip).
    pub flags: u8,
    /// Byte offset in the volume (its sector x 2048).
    pub offset: u64,
    /// The record's size: the stored size, or the inflated size of a gzip member.
    pub size: u64,
    /// Bytes from its sector to the next member's sector (or the volume end).
    pub extent: u64,
}

impl Member {
    /// A gzip member.
    pub fn gzip(&self) -> bool {
        self.flags & GZIP != 0
    }
}

/// A GT3 disc: `GT3.VOL`'s members and the disc's other files.
pub struct Gt3Disc<'a> {
    disc: &'a dyn DiscFiles,
    /// Members by volume path, sorted.
    pub members: BTreeMap<String, Member>,
    /// Directory paths (`""` the root, `courses/`, ...), in walk order.
    pub dirs: Vec<String>,
    /// The header's length (to the name table's end, its last 0xFF included).
    pub header_len: u64,
}

fn u32le(b: &[u8], o: usize) -> Result<u32, Error> {
    b.get(o..o + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(|| Error(format!("{VOL}: header offset {o:#x} past its end")))
}

fn read(disc: &dyn DiscFiles, off: u64, len: usize) -> Result<Vec<u8>, Error> {
    let b = disc
        .range(VOL, off, len)
        .ok_or_else(|| Error(format!("{VOL}: not in this image")))?;
    if b.len() != len {
        return Err(Error(format!("{VOL}: {len} bytes at {off} run past its end")));
    }
    Ok(b)
}

fn name(header: &[u8], off: u32) -> Result<String, Error> {
    let o = off as usize;
    let tail = header
        .get(o..)
        .ok_or_else(|| Error(format!("{VOL}: name offset {o:#x} outside the header")))?;
    let n = tail
        .iter()
        .position(|&b| b == 0xFF)
        .ok_or_else(|| Error(format!("{VOL}: name at {o:#x} has no end")))?;
    Ok(tail[..n].iter().map(|&b| char::from(b ^ 0xFF)).collect())
}

/// Where a gzip stream ends in `b` (its member's extent or the extent's tail): the end of the 4-byte trailer that
/// holds `size` (the inflated size), followed by zeros only. The size's highest nonzero byte is the last nonzero
/// byte, so the end is unique. None: no such trailer, or a size of 0 (mod 2^32: the trailer could be anywhere in
/// the zeros; [`end_in`] then inflates).
pub fn gzip_end(b: &[u8], size: u64) -> Option<usize> {
    let want = (size as u32).to_le_bytes();
    if want == [0; 4] {
        return None;
    }
    let z = b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1);
    (z.max(4)..=(z + 3).min(b.len())).find(|&p| b[p - 4..p] == want)
}

/// A gzip member's stream length in its whole extent `b`: from the trailer ([`gzip_end`]), else by inflating it,
/// else the whole extent.
pub fn end_in(b: &[u8], size: u64) -> usize {
    gzip_end(b, size)
        .or_else(|| inflate(b).ok().map(|(_, n)| n))
        .unwrap_or(b.len())
}

impl<'a> Gt3Disc<'a> {
    /// Reads `GT3.VOL`'s header and directory tree from `disc`.
    pub fn open(disc: &'a dyn DiscFiles) -> Result<Gt3Disc<'a>, Error> {
        let vol_size = disc
            .size(VOL)
            .ok_or_else(|| Error(format!("{VOL}: not in this image")))?;
        let head = read(disc, 0, 0x20)?;
        if head[..4] != MAGIC {
            return Err(Error(format!("{VOL}: magic {:02X?}, not AD 90 B9 AC", &head[..4])));
        }
        let names_end = u64::from(u32le(&head, 8)?);
        if names_end < 0x20 || names_end >= vol_size.min(64 << 20) {
            return Err(Error(format!("{VOL}: name table end {names_end:#x} is not plausible")));
        }
        let header_len = names_end + 1;
        let header = read(disc, 0, header_len as usize)?;
        let mut dirs = Vec::new();
        let mut members = BTreeMap::new();
        // (directory record, its path with a trailing `/`, depth)
        let mut todo = vec![(0x14u32, String::new(), 0usize)];
        while let Some((rec, path, depth)) = todo.pop() {
            if depth > 16 {
                return Err(Error(format!("{VOL}: directories nest deeper than 16 at {rec:#x}")));
            }
            let tag = u32le(&header, rec as usize)?;
            if (tag >> 24) & 1 == 0 {
                return Err(Error(format!("{VOL}: record {rec:#x} is not a directory")));
            }
            dirs.push(path.clone());
            let n = u32le(&header, rec as usize + 4)? as usize;
            if n > header.len() / 4 {
                return Err(Error(format!("{VOL}: directory {path:?}: {n} children")));
            }
            let mut sub = Vec::new();
            for i in 1..n {
                let k = u32le(&header, rec as usize + 8 + 4 * i)?;
                let t = u32le(&header, k as usize)?;
                let nm = name(&header, t & 0xFF_FFFF)?;
                if (t >> 24) & 1 != 0 {
                    sub.push((k, format!("{path}{nm}/"), depth + 1));
                    continue;
                }
                let sector = u64::from(u32le(&header, k as usize + 4)?);
                let m = Member {
                    record: k,
                    flags: (t >> 24) as u8,
                    offset: sector * SECTOR,
                    size: u64::from(u32le(&header, k as usize + 8)?),
                    extent: 0,
                };
                if members.insert(format!("{path}{nm}"), m).is_some() {
                    return Err(Error(format!("{VOL}: {path}{nm} listed twice")));
                }
            }
            // subdirectories after this listing's files, first one first
            todo.extend(sub.into_iter().rev());
        }
        let mut starts: Vec<u64> = members.values().map(|m| m.offset).collect();
        starts.sort_unstable();
        starts.dedup();
        let end = vol_size.div_ceil(SECTOR) * SECTOR;
        for (p, m) in &mut members {
            let i = starts.partition_point(|&x| x <= m.offset);
            let next = starts.get(i).copied().unwrap_or(end);
            m.extent = next.min(vol_size).saturating_sub(m.offset);
            if m.offset < header_len || m.offset > vol_size {
                return Err(Error(format!(
                    "{VOL}: {p}: sector {} outside the volume",
                    m.offset / SECTOR
                )));
            }
            if !m.gzip() && m.size > m.extent {
                return Err(Error(format!("{VOL}: {p}: {} bytes run into the next member", m.size)));
            }
            if m.gzip() && m.extent < 18 {
                return Err(Error(format!("{VOL}: {p}: gzip member in {} bytes", m.extent)));
            }
        }
        Ok(Gt3Disc {
            disc,
            members,
            dirs,
            header_len,
        })
    }

    fn pseudo(&self, path: &str) -> Option<Member> {
        (path == HEADER).then_some(Member {
            record: 0,
            flags: 0,
            offset: 0,
            size: self.header_len,
            extent: self.header_len,
        })
    }

    fn member(&self, path: &str) -> Option<Member> {
        self.members.get(path).copied().or_else(|| self.pseudo(path))
    }

    /// A member's stored length: `size`, or a gzip member's stream length ([`end_in`]; read from the extent's last
    /// 4 KiB when the trailer is there).
    pub fn stored_len(&self, m: &Member) -> Option<u64> {
        if !m.gzip() {
            return Some(m.size);
        }
        let n = m.extent.min(4096);
        let tail = self.disc.range(VOL, m.offset + m.extent - n, n as usize)?;
        if let Some(p) = gzip_end(&tail, m.size) {
            return Some(m.extent - n + p as u64);
        }
        let all = self.disc.range(VOL, m.offset, m.extent as usize)?;
        Some(end_in(&all, m.size) as u64)
    }

    /// A member's contents: a gzip member inflated (checked against its CRC-32 and the record's size), any other
    /// file as stored.
    pub fn contents(&self, path: &str) -> Result<Vec<u8>, Error> {
        let m = self.member(path);
        let b = self
            .file(path)
            .ok_or_else(|| Error(format!("{path}: not in this image")))?;
        match m {
            Some(m) if m.gzip() => {
                let (out, _) = inflate(&b).map_err(|e| Error(format!("{path}: {}", e.0)))?;
                if out.len() as u64 != m.size {
                    return Err(Error(format!(
                        "{path}: inflated {} bytes, the record says {}",
                        out.len(),
                        m.size
                    )));
                }
                Ok(out)
            }
            _ => Ok(b),
        }
    }

    /// Whether `path` is one of the disc's own files (not a volume member).
    fn on_disc(&self, path: &str) -> bool {
        path != VOL && self.member(path).is_none()
    }
}

impl DiscFiles for Gt3Disc<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        match self.member(path) {
            Some(m) if m.gzip() => {
                let mut b = self.disc.range(VOL, m.offset, m.extent as usize)?;
                let n = end_in(&b, m.size);
                b.truncate(n);
                Some(b)
            }
            Some(m) => self.disc.range(VOL, m.offset, m.size as usize),
            None if self.on_disc(path) => self.disc.file(path),
            None => None,
        }
    }
    fn paths(&self) -> Vec<String> {
        let mut p: Vec<String> = self.members.keys().cloned().collect();
        p.push(HEADER.to_string());
        p.extend(self.disc.paths().into_iter().filter(|x| x != VOL));
        p.sort();
        p
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        match self.member(path) {
            Some(m) => {
                let size = self.stored_len(&m)?;
                let a = off.min(size);
                let n = (len as u64).min(size - a) as usize;
                self.disc.range(VOL, m.offset + a, n)
            }
            None if self.on_disc(path) => self.disc.range(path, off, len),
            None => None,
        }
    }
    fn size(&self, path: &str) -> Option<u64> {
        match self.member(path) {
            Some(m) => self.stored_len(&m),
            None if self.on_disc(path) => self.disc.size(path),
            None => None,
        }
    }
}

/// A GT3 disc with its gzip members inflated: the files as the game reads them (row sources, course roots).
pub struct Inflated<'b, 'a>(pub &'b Gt3Disc<'a>);

impl DiscFiles for Inflated<'_, '_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.0.contents(path).ok()
    }
    fn paths(&self) -> Vec<String> {
        self.0.paths()
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        match self.0.member(path) {
            Some(m) if m.gzip() => {
                let f = self.file(path)?;
                let a = usize::try_from(off).unwrap_or(usize::MAX).min(f.len());
                Some(f[a..a.saturating_add(len).min(f.len())].to_vec())
            }
            _ => self.0.range(path, off, len),
        }
    }
    fn size(&self, path: &str) -> Option<u64> {
        match self.0.member(path) {
            Some(m) if m.gzip() => Some(m.size),
            _ => self.0.size(path),
        }
    }
}

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
const CRC: [u32; 256] = crc_table();

/// CRC-32 (the gzip one).
pub fn crc32(b: &[u8]) -> u32 {
    !b.iter()
        .fold(!0u32, |c, &x| CRC[((c ^ u32::from(x)) & 0xFF) as usize] ^ (c >> 8))
}

/// A gzip stream's data and the stream's length (RFC 1952: header and its optional fields, raw deflate, CRC-32 and
/// size trailer, both checked). Bytes after the trailer are ignored.
pub fn inflate(d: &[u8]) -> Result<(Vec<u8>, usize), Error> {
    use miniz_oxide::inflate::stream::{InflateState, inflate as step};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    if d.get(..3) != Some(&[0x1F, 0x8B, 8]) {
        return Err(Error("not gzip".into()));
    }
    let flags = d[3];
    let mut o = 10usize;
    if flags & 4 != 0 {
        let x = d.get(o..o + 2).ok_or_else(|| Error("gzip: short".into()))?;
        o += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            o += d
                .get(o..)
                .and_then(|r| r.iter().position(|c| *c == 0))
                .ok_or_else(|| Error("gzip: name".into()))?
                + 1;
        }
    }
    if flags & 2 != 0 {
        o += 2;
    }
    let mut input = d.get(o..).ok_or_else(|| Error("gzip: short".into()))?;
    let mut st = InflateState::new_boxed(DataFormat::Raw);
    let mut out = Vec::with_capacity(d.len() * 3);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let r = step(&mut st, input, &mut buf, MZFlush::None);
        input = &input[r.bytes_consumed..];
        out.extend_from_slice(&buf[..r.bytes_written]);
        match r.status {
            Ok(MZStatus::StreamEnd) => break,
            Ok(_) if r.bytes_consumed > 0 || r.bytes_written > 0 => {}
            Err(miniz_oxide::MZError::Buf) if r.bytes_written > 0 => {}
            s => {
                return Err(Error(format!(
                    "gzip: inflate stopped ({s:?}) with {} bytes left",
                    input.len()
                )));
            }
        }
    }
    let end = d.len() - input.len() + 8;
    let t = input.get(..8).ok_or_else(|| Error("gzip: no trailer".into()))?;
    let crc = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
    let size = u32::from_le_bytes([t[4], t[5], t[6], t[7]]);
    if size != out.len() as u32 {
        return Err(Error(format!("gzip: {} bytes, the trailer says {size}", out.len())));
    }
    if crc != crc32(&out) {
        return Err(Error("gzip: CRC-32 differs".into()));
    }
    Ok((out, end))
}

#[cfg(test)]
mod tests;
