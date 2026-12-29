//! GT2's game volume `GT2.VOL` (`GTFS`) read from a disc, in place: its members by their volume paths
//! (`carparam/usa_gtmode_data.dat.gz`, `gtmenu/commonpic.dat`), beside the disc's other files by their ISO names
//! (`SCUS_944.88`, `GT2.OVL`, `MUSIC.DAT`). Member bytes are as stored (the game's own gzip kept).
//!
//! The layout is the game's (layouts `ProgVolHeader`, `ProgVolIndexWord`, `ProgVolDirRecord`): a 16-byte header
//! (`GTFS`, u16 index word count at +8), index words from +0x10 (word >> 11 = first sector, low 11 bits = the last
//! sector's zero padding; size = (next & !0x7FF) - word, resident `8005D7B8`), entry 0 = header and index, entry 1 =
//! the directory: 32-byte records (u16 entry or listing start at +4, flags at +6: bit 0 directory, bit 7 last of its
//! listing; name at +7), the root listing from record 0 (boot `800100E4`). Every subdirectory listing opens with a
//! `..` directory record pointing back to record 0; it is skipped.

use std::collections::BTreeMap;

use ovol::format::Error;
use title_disc::disc::DiscFiles;

/// The volume's file on the disc.
pub const VOL: &str = "GT2.VOL";

/// One member: where it sits in `GT2.VOL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its index entry.
    pub entry: u32,
    /// Byte offset in the volume.
    pub offset: u64,
    /// Size in bytes.
    pub size: u64,
}

/// A GT2 disc: `GT2.VOL`'s members and the disc's other files.
pub struct Gt2Disc<'a> {
    disc: &'a dyn DiscFiles,
    /// Members by volume path, sorted.
    pub members: BTreeMap<String, Member>,
    /// Index entries no directory record names (entry 0 and 1 included), as `vol/entry-<n>`.
    pub unnamed: BTreeMap<String, Member>,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn name_is_parent(r: &[u8]) -> bool {
    r[7..].split(|&b| b == 0).next() == Some(b"..".as_slice())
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

impl<'a> Gt2Disc<'a> {
    /// Reads `GT2.VOL`'s header, index and directory from `disc`.
    pub fn open(disc: &'a dyn DiscFiles) -> Result<Gt2Disc<'a>, Error> {
        let head = read(disc, 0, 16)?;
        if &head[..4] != b"GTFS" {
            return Err(Error(format!("{VOL}: no GTFS tag")));
        }
        let nwords = usize::from(u16le(&head, 8));
        if nwords < 3 {
            return Err(Error(format!("{VOL}: {nwords} index words")));
        }
        let iw = read(disc, 0x10, 4 * nwords)?;
        let words: Vec<u32> = iw
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let vol_size = disc.size(VOL).unwrap_or(0);
        let entry = |i: usize| -> Result<Member, Error> {
            let (w, next) = (words[i], words[i + 1]);
            let start = u64::from(w & !0x7FF);
            let size = u64::from(next & !0x7FF)
                .checked_sub(u64::from(w))
                .ok_or_else(|| Error(format!("{VOL}: entry {i} ends before it starts")))?;
            if start + size > vol_size {
                return Err(Error(format!("{VOL}: entry {i} runs past the volume")));
            }
            Ok(Member {
                entry: i as u32,
                offset: start,
                size,
            })
        };
        let dm = entry(1)?;
        let dir = read(disc, dm.offset, dm.size as usize)?;
        let records = dir.len() / 32;
        let mut members = BTreeMap::new();
        let mut named = vec![false; nwords - 1];
        named[0] = true;
        named[1] = true;
        // (listing start, path prefix, depth)
        let mut todo = vec![(0usize, String::new(), 0usize)];
        while let Some((start, prefix, depth)) = todo.pop() {
            if depth > 16 {
                return Err(Error(format!("{VOL}: directories nest deeper than 16")));
            }
            let mut rec = start;
            loop {
                if rec >= records {
                    return Err(Error(format!("{VOL}: listing {prefix:?} runs past the directory")));
                }
                let r = &dir[rec * 32..rec * 32 + 32];
                let name = r[7..].split(|&b| b == 0).next().unwrap_or_default();
                let name = String::from_utf8_lossy(name).to_string();
                let path = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}/{}", name)
                };
                let idx = usize::from(u16le(r, 4));
                if name_is_parent(r) {
                    // every subdirectory listing opens with `..` (back to the root listing)
                } else if r[6] & 1 != 0 {
                    todo.push((idx, path, depth + 1));
                } else {
                    if idx + 1 >= nwords {
                        return Err(Error(format!("{VOL}: {path}: entry {idx} past the index")));
                    }
                    named[idx] = true;
                    members.insert(path, entry(idx)?);
                }
                if r[6] & 0x80 != 0 {
                    break;
                }
                rec += 1;
            }
        }
        let mut unnamed = BTreeMap::new();
        for (i, n) in named.iter().enumerate() {
            if !n || i < 2 {
                unnamed.insert(format!("vol/entry-{i}"), entry(i)?);
            }
        }
        Ok(Gt2Disc { disc, members, unnamed })
    }

    fn member(&self, path: &str) -> Option<&Member> {
        self.members.get(path).or_else(|| self.unnamed.get(path))
    }

    /// Whether `path` is one of the disc's own files (not a volume member).
    fn on_disc(&self, path: &str) -> bool {
        path != VOL && self.member(path).is_none()
    }
}

impl DiscFiles for Gt2Disc<'_> {
    fn file(&self, path: &str) -> Option<Vec<u8>> {
        match self.member(path) {
            Some(m) => self.disc.range(VOL, m.offset, m.size as usize),
            None if self.on_disc(path) => self.disc.file(path),
            None => None,
        }
    }
    fn paths(&self) -> Vec<String> {
        let mut p: Vec<String> = self.members.keys().chain(self.unnamed.keys()).cloned().collect();
        p.extend(self.disc.paths().into_iter().filter(|x| x != VOL));
        p.sort();
        p
    }
    fn range(&self, path: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        match self.member(path) {
            Some(m) => {
                let a = off.min(m.size);
                let n = (len as u64).min(m.size - a) as usize;
                self.disc.range(VOL, m.offset + a, n)
            }
            None if self.on_disc(path) => self.disc.range(path, off, len),
            None => None,
        }
    }
    fn size(&self, path: &str) -> Option<u64> {
        match self.member(path) {
            Some(m) => Some(m.size),
            None if self.on_disc(path) => self.disc.size(path),
            None => None,
        }
    }
}
