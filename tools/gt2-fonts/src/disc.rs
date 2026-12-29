//! The disc files the fonts come from, read in place: the executable (`SCUS_944.88`, racefont glyph tables), the
//! overlays of `GT2.OVL` (ovl0's HUD sprite tables, ovl4's GT-mode menu fonts) and `GT2.VOL` members (textures,
//! `arcade/arc_fontinfo`). Addresses are RAM addresses as the game sees them.

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use title_gt2::vol::Gt2Disc;

use crate::Error;

/// Where the overlays load (every overlay of `GT2.OVL` starts at this address).
pub const OVL_BASE: u32 = 0x8001_0000;

/// The executable, the overlays and the volume members the tool reads.
pub struct Sources {
    img: Image,
    exe: Vec<u8>,
    t_addr: u32,
    ovl: Vec<Vec<u8>>,
    files: Vec<(String, Vec<u8>)>,
}

fn u32le(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

/// Inflates the gzip members of `GT2.OVL` in order (each member's raw deflate, the next member after it).
fn overlays(d: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    use miniz_oxide::inflate::TINFLStatus;
    use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
    let mut out = Vec::new();
    let mut p = 0usize;
    while p + 10 < d.len() && out.len() < 6 {
        if d[p..p + 3] != [0x1F, 0x8B, 8] {
            p += 1;
            continue;
        }
        let flags = d[p + 3];
        let mut o = p + 10;
        if flags & 4 != 0 {
            let n = d.get(o..o + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])));
            o += 2 + n.ok_or_else(|| Error("GT2.OVL: short gzip header".into()))?;
        }
        for bit in [8u8, 16] {
            if flags & bit != 0 {
                let z = d.get(o..).and_then(|r| r.iter().position(|c| *c == 0));
                o += z.ok_or_else(|| Error("GT2.OVL: gzip name runs off".into()))? + 1;
            }
        }
        if flags & 2 != 0 {
            o += 2;
        }
        let body = d.get(o..).ok_or_else(|| Error("GT2.OVL: short".into()))?;
        let mut st = DecompressorOxide::new();
        let mut buf = vec![0u8; 4 << 20];
        let (status, used, wrote) = decompress(
            &mut st,
            body,
            &mut buf,
            0,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        if status != TINFLStatus::Done {
            return Err(Error(format!(
                "GT2.OVL: overlay {} does not inflate ({status:?})",
                out.len()
            )));
        }
        buf.truncate(wrote);
        out.push(buf);
        // the gzip trailer (crc, size) follows the deflate data
        p = o + used + 8;
    }
    if out.len() < 5 {
        return Err(Error(format!("GT2.OVL: {} overlays, expected 6", out.len())));
    }
    Ok(out)
}

impl Sources {
    /// Reads what the fonts need from the disc image at `path` (`.cue`, `.bin` or `.iso`).
    pub fn open(path: &std::path::Path) -> Result<Sources, Error> {
        let img = Image::open(path).map_err(|e| Error(format!("{}: {e}", path.display())))?;
        let gt2 = Gt2Disc::open(&img).map_err(|e| Error(format!("GT2.VOL: {}", e.0)))?;
        let exe = gt2
            .file("SCUS_944.88")
            .ok_or_else(|| Error("SCUS_944.88: not on this disc".into()))?;
        if exe.get(..8) != Some(b"PS-X EXE".as_slice()) {
            return Err(Error("SCUS_944.88: not a PS-X EXE".into()));
        }
        let t_addr = u32le(&exe, 0x18).ok_or_else(|| Error("SCUS_944.88: short".into()))?;
        let ovl = overlays(
            &gt2.file("GT2.OVL")
                .ok_or_else(|| Error("GT2.OVL: not on this disc".into()))?,
        )?;
        let mut files = Vec::new();
        for p in [
            "font/racefont.dat",
            "arcade/arc_font.tim",
            "arcade/arc_fontinfo",
            "arcade/gtmode_font.tim",
        ] {
            let raw = gt2.file(p).ok_or_else(|| Error(format!("{p}: not in GT2.VOL")))?;
            let b = title_gt2::gz::maybe_gunzip(raw).map_err(|e| Error(format!("{p}: {}", e.0)))?;
            files.push((p.to_string(), b));
        }
        drop(gt2);
        Ok(Sources {
            img,
            exe,
            t_addr,
            ovl,
            files,
        })
    }

    /// `n` bytes at RAM address `addr` of the executable (`ovl` None) or of overlay `ovl`.
    pub fn rd(&self, addr: u32, n: usize, ovl: Option<usize>) -> Result<&[u8], Error> {
        let (img, off) = match ovl {
            Some(k) => {
                let img = self.ovl.get(k).ok_or_else(|| Error(format!("no overlay {k}")))?;
                (img, addr.checked_sub(OVL_BASE).map(|o| o as usize))
            }
            None => (&self.exe, addr.checked_sub(self.t_addr).map(|o| o as usize + 0x800)),
        };
        off.and_then(|o| img.get(o..o + n)).ok_or_else(|| {
            Error(format!(
                "{n} bytes at 0x{addr:08X} (overlay {ovl:?}) are outside the image"
            ))
        })
    }

    /// A u32 at `addr`.
    pub fn word(&self, addr: u32, ovl: Option<usize>) -> Result<u32, Error> {
        let b = self.rd(addr, 4, ovl)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Any file of the disc or the volume, inflated if it is gzip.
    pub fn file(&self, path: &str) -> Result<Vec<u8>, Error> {
        let gt2 = Gt2Disc::open(&self.img).map_err(|e| Error(format!("GT2.VOL: {}", e.0)))?;
        let raw = gt2
            .file(path)
            .ok_or_else(|| Error(format!("{path}: not on this disc")))?;
        title_gt2::gz::maybe_gunzip(raw).map_err(|e| Error(format!("{path}: {}", e.0)))
    }

    /// A volume member read at open (inflated if it was gzip).
    pub fn vol(&self, path: &str) -> Result<&[u8], Error> {
        self.files
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, b)| b.as_slice())
            .ok_or_else(|| Error(format!("{path}: not read")))
    }
}
