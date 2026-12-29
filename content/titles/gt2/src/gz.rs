//! GT2.VOL's gzip members (RFC 1952: the header, its optional fields, raw deflate).

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use ovol::format::Error;

fn u16_at(d: &[u8], o: usize) -> Result<usize, Error> {
    d.get(o..o + 2)
        .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
        .ok_or(Error("gzip: short".into()))
}

/// The length of the gzip header at the start of `d`.
fn header_len(d: &[u8]) -> Result<usize, Error> {
    if d.get(..3) != Some(&[0x1F, 0x8B, 8]) {
        return Err(Error("not gzip".into()));
    }
    let flags = d[3];
    let mut o = 10;
    if flags & 4 != 0 {
        o += 2 + u16_at(d, o)?;
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            o += d
                .get(o..)
                .and_then(|r| r.iter().position(|c| *c == 0))
                .ok_or(Error("gzip: name".into()))?
                + 1;
        }
    }
    if flags & 2 != 0 {
        o += 2;
    }
    if o > d.len() {
        return Err(Error("gzip: short".into()));
    }
    Ok(o)
}

/// The most one member may inflate to.
const LIMIT: usize = 64 << 20;

/// A gzip member's data.
pub fn gunzip(d: &[u8]) -> Result<Vec<u8>, Error> {
    let body = d.get(header_len(d)?..).ok_or(Error("gzip: short".into()))?;
    miniz_oxide::inflate::decompress_to_vec_with_limit(body, LIMIT).map_err(|e| Error(format!("gzip: {e:?}")))
}

/// `d` inflated when it is gzip, else as it is.
pub fn maybe_gunzip(d: Vec<u8>) -> Result<Vec<u8>, Error> {
    if d.starts_with(&[0x1F, 0x8B]) {
        gunzip(&d)
    } else {
        Ok(d)
    }
}

/// Every member of a file of gzip members, each inflated (zero bytes between and after members skipped).
pub fn gunzip_members(d: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
    let mut out = Vec::new();
    let mut o = 0;
    while o < d.len() {
        let rest = &d[o..];
        if rest.iter().all(|&b| b == 0) {
            break;
        }
        let head = header_len(rest).map_err(|e| Error(format!("member at {o:#x}: {}", e.0)))?;
        let mut input = &rest[head..];
        let mut state = InflateState::new_boxed(DataFormat::Raw);
        let mut chunk = vec![0u8; 1 << 16];
        let mut data = Vec::new();
        let mut used = 0;
        loop {
            let r = inflate(&mut state, input, &mut chunk, MZFlush::None);
            used += r.bytes_consumed;
            input = &input[r.bytes_consumed..];
            data.extend_from_slice(&chunk[..r.bytes_written]);
            match r.status {
                Ok(MZStatus::StreamEnd) => break,
                Ok(_) if r.bytes_consumed == 0 && r.bytes_written == 0 => {
                    return Err(Error(format!("gzip: member at {o:#x} ends early")));
                }
                Ok(_) => {}
                Err(e) => return Err(Error(format!("gzip: member at {o:#x}: {e:?}"))),
            }
            if data.len() > LIMIT {
                return Err(Error(format!("gzip: member at {o:#x} inflates past {LIMIT} bytes")));
            }
        }
        out.push(data);
        // the member's CRC-32 and size follow its deflate stream, then zero padding (GT2 starts each member on a
        // 2,048-byte sector)
        o += head + used + 8;
        while d.get(o) == Some(&0) {
            o += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
