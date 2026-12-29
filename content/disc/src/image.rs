//! A player's disc image, read in place and read only: `.cue` (its first data track's `.bin`), a bare `.bin`
//! (2352- or 2336-byte sectors) or an `.iso` (2048-byte sectors, PS1 or PS2). Its ISO 9660 file system is walked
//! once at open (a dual-layer DVD's second layer too); files read on demand by positional reads. Nothing is
//! extracted to disk.
//!
//! File bytes are the disc's: a Mode 2 Form 1 file is its 2048-byte user data; a file the XA attributes mark as
//! Form 2 (XA audio, movie streams) is its whole 2336-byte sectors (subheader, data, EDC), since Form 2 data does
//! not fit 2048-byte reads. Paths are as on the disc (`SYSTEM.CNF`, `DATA/X.BIN`), with the `;1` version cut.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use ovol::io::read_at;

use crate::disc::DiscFiles;

/// Bytes of user data in a Form 1 sector.
pub const SECTOR: usize = 2048;
/// Bytes of a Form 2 sector as stored for a Form 2 file (subheader, data, EDC).
pub const FORM2: usize = 2336;
/// The magic of the earlier port's Form 2 container.
pub const XA_MAGIC: &[u8; 8] = b"PSX-XA\x1A\0";
/// That container's header size, bytes.
pub const XA_HEADER: usize = 32;

/// A Form 2 file in that container: `PSX-XA\x1A\0`, u32 version 1, u32 sectors, u32 first sector, u32 sector
/// size 2336, zeros to 32 bytes, then the sectors.
pub fn xa_file(img: &Image, name: &str) -> Result<Vec<u8>, ovol::format::Error> {
    use ovol::format::Error;
    let f = img
        .files
        .get(name)
        .ok_or_else(|| Error(format!("{name}: not on the disc")))?;
    let sectors = u32::try_from(f.sectors()).map_err(|_| Error(format!("{name}: too many sectors")))?;
    let mut b = Vec::with_capacity(XA_HEADER + sectors as usize * FORM2);
    b.extend_from_slice(XA_MAGIC);
    for w in [1, sectors, f.lba, FORM2 as u32] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.resize(XA_HEADER, 0);
    b.extend_from_slice(&img.read_file(f).map_err(|e| Error(format!("{name}: {e}")))?);
    Ok(b)
}

/// How the image stores a sector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// 2048 bytes a sector: user data only (`.iso`).
    User,
    /// 2352 bytes a sector: sync, header, then Mode 1 or Mode 2 data (`.bin`).
    Raw,
    /// 2336 bytes a sector: Mode 2 without sync and header.
    Mode2,
}

impl Layout {
    fn size(self) -> u64 {
        match self {
            Layout::User => 2048,
            Layout::Raw => 2352,
            Layout::Mode2 => 2336,
        }
    }
}

/// A file on the disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsoFile {
    /// Its first sector.
    pub lba: u32,
    /// Its size in bytes as the directory gives it (Form 1 data bytes).
    pub size: u64,
    /// Marked Form 2 by its XA attributes: read as whole 2336-byte sectors.
    pub form2: bool,
}

impl IsoFile {
    /// Sectors the file spans.
    pub fn sectors(&self) -> u64 {
        self.size.div_ceil(SECTOR as u64)
    }
}

/// An opened disc image.
pub struct Image {
    /// The file holding the data track.
    pub path: PathBuf,
    file: File,
    /// How it stores sectors.
    pub layout: Layout,
    /// The ISO 9660 volume ID (`GT2`, `SCES_502.94`, ...), trimmed.
    pub volume_id: String,
    /// Every file by its disc path, sorted.
    pub files: BTreeMap<String, IsoFile>,
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// The data track a `.cue` names: its file (relative to the cue) and layout (from the first `TRACK` line).
fn cue_track(cue: &Path) -> io::Result<(PathBuf, Layout)> {
    let text = std::fs::read_to_string(cue)?;
    let mut file: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        let upper = l.to_ascii_uppercase();
        if upper.starts_with("FILE ") {
            let name = match (l.find('"'), l.rfind('"')) {
                (Some(a), Some(b)) if b > a => l[a + 1..b].to_string(),
                _ => l[5..].split_whitespace().next().unwrap_or_default().to_string(),
            };
            file = Some(name);
        } else if upper.starts_with("TRACK ") {
            let layout = if upper.contains("MODE1/2048") || upper.contains("MODE2/2048") {
                Layout::User
            } else if upper.contains("/2352") {
                Layout::Raw
            } else if upper.contains("MODE2/2336") {
                Layout::Mode2
            } else {
                continue; // an audio track before the data track
            };
            let name = file.ok_or_else(|| bad(format!("{}: TRACK before FILE", cue.display())))?;
            let dir = cue.parent().unwrap_or(Path::new("."));
            return Ok((dir.join(name), layout));
        }
    }
    Err(bad(format!("{}: no data track", cue.display())))
}

/// A bare image's layout, from its size and the first sector's sync pattern.
fn guess(file: &File, len: u64) -> io::Result<Layout> {
    const SYNC: [u8; 12] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];
    if len >= 2352 && len.is_multiple_of(2352) {
        let mut head = [0u8; 12];
        read_at(file, &mut head, 0)?;
        if head == SYNC {
            return Ok(Layout::Raw);
        }
    }
    if len.is_multiple_of(2048) {
        return Ok(Layout::User);
    }
    if len.is_multiple_of(2336) {
        return Ok(Layout::Mode2);
    }
    Err(bad("not a disc image: size fits no sector layout"))
}

impl Image {
    /// Opens a `.cue`, `.bin` or `.iso` and reads its file system.
    pub fn open(path: &Path) -> io::Result<Image> {
        let is_cue = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue"));
        let (data, cue_layout) = if is_cue {
            let (p, l) = cue_track(path)?;
            (p, Some(l))
        } else {
            (path.to_path_buf(), None)
        };
        let file = File::open(&data).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", data.display())))?;
        let len = file.metadata()?.len();
        let layout = match cue_layout {
            Some(l) => l,
            None => guess(&file, len)?,
        };
        let mut img = Image {
            path: data,
            file,
            layout,
            volume_id: String::new(),
            files: BTreeMap::new(),
        };
        let pvd = img.sector(16)?;
        if &pvd[1..6] != b"CD001" || pvd[0] != 1 {
            return Err(bad(format!(
                "{}: no ISO 9660 primary volume descriptor",
                img.path.display()
            )));
        }
        img.volume_id = String::from_utf8_lossy(&pvd[40..72])
            .trim_matches(|c: char| c == ' ' || c == '\0')
            .to_string();
        let root = &pvd[156..156 + 34];
        let mut files = BTreeMap::new();
        img.walk(0, u32le(root, 2), u32le(root, 10), "", 0, &mut files)?;
        img.second_layer(u32le(&pvd, 80), len, &mut files)?;
        img.files = files;
        Ok(img)
    }

    /// A dual-layer DVD's second layer (PS2 DVD-9: GT4's `GT4L1.VOL`): when the image runs past the first layer's
    /// volume space (`l0` sectors, PVD +80), the second layer's own ISO 9660 descriptor sits at sector `l0` and its
    /// LBAs count from `l0 - 16`. Its files join the same list by their paths; a first-layer file of the same path
    /// wins.
    fn second_layer(&self, l0: u32, len: u64, files: &mut BTreeMap<String, IsoFile>) -> io::Result<()> {
        if self.layout != Layout::User || l0 <= 16 || u64::from(l0) >= len / self.layout.size() {
            return Ok(());
        }
        let pvd = self.sector(u64::from(l0))?;
        if &pvd[1..6] != b"CD001" || pvd[0] != 1 {
            return Ok(());
        }
        let root = &pvd[156..156 + 34];
        let mut more = BTreeMap::new();
        self.walk(l0 - 16, u32le(root, 2), u32le(root, 10), "", 0, &mut more)?;
        for (p, f) in more {
            files.entry(p).or_insert(f);
        }
        Ok(())
    }

    /// Sector `lba`'s raw bytes in the image (its whole stored size).
    fn raw(&self, lba: u64) -> io::Result<Vec<u8>> {
        let n = self.layout.size();
        let mut buf = vec![0u8; n as usize];
        read_at(&self.file, &mut buf, lba * n)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: sector {lba}: {e}", self.path.display())))?;
        Ok(buf)
    }

    /// Sector `lba`'s 2048 bytes of user data (Mode 1, or Mode 2 Form 1).
    pub fn sector(&self, lba: u64) -> io::Result<Vec<u8>> {
        let s = self.raw(lba)?;
        Ok(match self.layout {
            Layout::User => s,
            Layout::Raw if s[15] == 1 => s[16..16 + SECTOR].to_vec(),
            Layout::Raw => s[24..24 + SECTOR].to_vec(),
            Layout::Mode2 => s[8..8 + SECTOR].to_vec(),
        })
    }

    /// Sector `lba` as a Form 2 file stores it: 2336 bytes from the subheader on.
    fn form2(&self, lba: u64) -> io::Result<Vec<u8>> {
        let s = self.raw(lba)?;
        match self.layout {
            Layout::Raw => Ok(s[16..16 + FORM2].to_vec()),
            Layout::Mode2 => Ok(s),
            Layout::User => Err(bad("a Form 2 file in a 2048-byte image")),
        }
    }

    /// `len` bytes of user data from sector `lba` on.
    pub fn read(&self, lba: u64, len: usize) -> io::Result<Vec<u8>> {
        if self.layout == Layout::User {
            let mut buf = vec![0u8; len];
            read_at(&self.file, &mut buf, lba * 2048)?;
            return Ok(buf);
        }
        let mut out = Vec::with_capacity(len + SECTOR);
        let mut s = lba;
        while out.len() < len {
            out.extend_from_slice(&self.sector(s)?);
            s += 1;
        }
        out.truncate(len);
        Ok(out)
    }

    /// Walks a directory; `base` is added to every LBA (0 on the first layer).
    fn walk(
        &self,
        base: u32,
        lba: u32,
        size: u32,
        prefix: &str,
        depth: usize,
        out: &mut BTreeMap<String, IsoFile>,
    ) -> io::Result<()> {
        if depth > 32 {
            return Err(bad("directory nesting deeper than 32"));
        }
        let d = self.read(u64::from(base) + u64::from(lba), size as usize)?;
        let mut p = 0;
        while p < d.len() {
            let n = d[p] as usize;
            if n == 0 {
                p = (p / SECTOR + 1) * SECTOR; // records never cross a sector: the rest is padding
                continue;
            }
            if p + n > d.len() || n < 34 {
                return Err(bad(format!("directory {prefix:?}: record at {p} runs past its sector")));
            }
            let r = &d[p..p + n];
            let name_len = r[32] as usize;
            if 33 + name_len > n {
                return Err(bad(format!("directory {prefix:?}: name past its record")));
            }
            let id = &r[33..33 + name_len];
            p += n;
            if id == [0] || id == [1] {
                continue; // . and ..
            }
            let name = String::from_utf8_lossy(id);
            let name = name
                .split(';')
                .next()
                .unwrap_or_default()
                .trim_end_matches('.')
                .to_string();
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let (flba, fsize) = (u32le(r, 2), u32le(r, 10));
            if r[25] & 2 != 0 {
                self.walk(base, flba, fsize, &path, depth + 1, out)?;
                continue;
            }
            // XA system use: "XA" at +6 of the area after the (padded) name; attributes big-endian at +4.
            let su = 33 + name_len + (1 - name_len % 2);
            let form2 = r.len() >= su + 8 && &r[su + 6..su + 8] == b"XA" && {
                let attr = u16::from_be_bytes([r[su + 4], r[su + 5]]);
                attr & 0x1000 != 0
            };
            let flba = base
                .checked_add(flba)
                .ok_or_else(|| bad(format!("{path}: LBA past 32 bits")))?;
            out.insert(
                path,
                IsoFile {
                    lba: flba,
                    size: u64::from(fsize),
                    form2,
                },
            );
        }
        Ok(())
    }

    /// A file's bytes (see the module note for Form 2 files).
    pub fn read_file(&self, f: &IsoFile) -> io::Result<Vec<u8>> {
        if f.form2 {
            let mut out = Vec::with_capacity(f.sectors() as usize * FORM2);
            for s in 0..f.sectors() {
                out.extend_from_slice(&self.form2(u64::from(f.lba) + s)?);
            }
            return Ok(out);
        }
        self.read(u64::from(f.lba), f.size as usize)
    }

    /// `len` bytes of a Form 1 file from byte `off` (clipped to the file's end).
    pub fn read_range(&self, f: &IsoFile, off: u64, len: usize) -> io::Result<Vec<u8>> {
        if f.form2 {
            return Err(bad("a range of a Form 2 file"));
        }
        let end = (off + len as u64).min(f.size);
        if off >= end {
            return Ok(Vec::new());
        }
        let first = off / SECTOR as u64;
        let skip = (off % SECTOR as u64) as usize;
        let mut b = self.read(u64::from(f.lba) + first, skip + (end - off) as usize)?;
        b.drain(..skip);
        Ok(b)
    }
}

impl DiscFiles for Image {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.read_file(self.files.get(path)?).ok()
    }
    fn paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        self.read_range(self.files.get(path)?, off, len).ok()
    }
    fn size(&self, path: &str) -> Option<u64> {
        let f = self.files.get(path)?;
        Some(if f.form2 { f.sectors() * FORM2 as u64 } else { f.size })
    }
}

#[cfg(test)]
mod tests;
