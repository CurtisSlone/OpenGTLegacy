//! The byte rules stored files share: the CRC-32, a checked little-endian reader, text and chunk fields, and the
//! header of a file with a version and a check. Each format's fields, versions and messages are its caller's.
//!
//! ```text
//! text     u16 byte length, UTF-8
//! chunk    tag (4 bytes)  u32 length  data
//! header   magic (4 bytes)  u16 version (1 and up)  u16 word (the format's)  u32 CRC-32 of the body
//! ```
//!
//! The header is [`HEADER`] bytes; the body is every byte after it.

/// CRC-32 (IEEE, zlib's).
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// Appends `s` as text: its byte length as a u16, then its bytes. Text over 65,535 bytes is cut there.
pub fn put_text(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(u16::MAX as usize);
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.extend_from_slice(&b[..n]);
}

/// Appends a chunk: `tag`, the length of `data` as a u32, then `data`.
pub fn put_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(tag);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

/// What a [`Reader`] could not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The bytes end before the field does. `at`: where the field starts.
    Short { at: usize },
    /// A field's length is past what an offset can hold. `at`: where the field starts.
    Length { at: usize },
    /// The bytes end inside the data of the chunk `tag`.
    Chunk { tag: [u8; 4] },
    /// A text field is not UTF-8.
    Text,
}

/// A format's error for a [`Fault`]. `self` carries what the message needs (a chunk's name, say).
pub trait Refuse {
    type Error;
    fn refuse(&self, fault: Fault) -> Self::Error;
}

/// A reader over bytes, little-endian. Every read is checked against the bytes that are there; a read that fails
/// gives the error of `R` and the reader must not be used further.
pub struct Reader<'a, R> {
    bytes: &'a [u8],
    at: usize,
    refuse: R,
}

impl<'a, R: Refuse> Reader<'a, R> {
    /// A reader at the start of `bytes`.
    pub fn new(bytes: &'a [u8], refuse: R) -> Self {
        Reader { bytes, at: 0, refuse }
    }

    /// How many bytes are not read yet.
    pub fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// Whether every byte is read.
    pub fn done(&self) -> bool {
        self.at == self.bytes.len()
    }

    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], R::Error> {
        let end = self.at.checked_add(n).ok_or_else(|| self.refuse.refuse(Fault::Length { at: self.at }))?;
        let s = self.bytes.get(self.at..end);
        let s = s.ok_or_else(|| self.refuse.refuse(Fault::Short { at: self.at }))?;
        self.at = end;
        Ok(s)
    }

    /// The next `N` bytes.
    pub fn arr<const N: usize>(&mut self) -> Result<[u8; N], R::Error> {
        let at = self.at;
        self.take(N)?.try_into().map_err(|_| self.refuse.refuse(Fault::Short { at }))
    }

    pub fn u8(&mut self) -> Result<u8, R::Error> {
        Ok(self.arr::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u16, R::Error> {
        self.arr().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Result<u32, R::Error> {
        self.arr().map(u32::from_le_bytes)
    }

    /// A text field. Bytes that are not UTF-8 are a [`Fault::Text`].
    pub fn text(&mut self) -> Result<String, R::Error> {
        let n = usize::from(self.u16()?);
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| self.refuse.refuse(Fault::Text))
    }

    /// A text field, with U+FFFD in place of bytes that are not UTF-8.
    pub fn text_lossy(&mut self) -> Result<String, R::Error> {
        let n = usize::from(self.u16()?);
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    /// The next chunk: its tag and its data. A header cut short is a [`Fault::Short`], data cut short a
    /// [`Fault::Chunk`].
    pub fn chunk(&mut self) -> Result<([u8; 4], &'a [u8]), R::Error> {
        let head: [u8; 8] = self.arr()?;
        let tag = [head[0], head[1], head[2], head[3]];
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let end = self.at.checked_add(len);
        let data = end.and_then(|end| self.bytes.get(self.at..end));
        let data = data.ok_or_else(|| self.refuse.refuse(Fault::Chunk { tag }))?;
        self.at += len;
        Ok((tag, data))
    }
}

/// The length of a file's header.
pub const HEADER: usize = 12;

/// File bytes: the header for `magic`, `version` and `word` (its CRC-32 is of `body`), then `body`.
pub fn seal(magic: &[u8; 4], version: u16, word: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + HEADER);
    out.extend_from_slice(magic);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&word.to_le_bytes());
    out.extend_from_slice(&crc32(body).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// Why bytes are not a file [`open`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The first four bytes are not the format's.
    Magic,
    /// The bytes end inside the header.
    Short,
    /// Version `found` is past `reads`, the newest the caller reads.
    Newer { found: u16, reads: u16 },
    /// Version 0, which no writer writes.
    Zero,
    /// The body does not match the header's CRC-32.
    Check,
}

/// A file's header, read and checked but for the CRC-32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub version: u16,
    /// The header's second u16: the format's own (flags, a count).
    pub word: u16,
    crc: u32,
    body: &'a [u8],
}

/// The header of file `bytes`, for a format of `magic` whose newest version read is `reads`. The checks run in
/// the header's order: the magic, the version as soon as its bytes are there, then the header's length.
pub fn open<'a>(bytes: &'a [u8], magic: &[u8; 4], reads: u16) -> Result<Envelope<'a>, Refusal> {
    if bytes.get(..4) != Some(magic.as_slice()) {
        return Err(Refusal::Magic);
    }
    let &[v0, v1] = bytes.get(4..6).ok_or(Refusal::Short)? else { return Err(Refusal::Short) };
    let version = u16::from_le_bytes([v0, v1]);
    if version > reads {
        return Err(Refusal::Newer { found: version, reads });
    }
    if version == 0 {
        return Err(Refusal::Zero);
    }
    let &[w0, w1, c0, c1, c2, c3] = bytes.get(6..HEADER).ok_or(Refusal::Short)? else { return Err(Refusal::Short) };
    Ok(Envelope {
        version,
        word: u16::from_le_bytes([w0, w1]),
        crc: u32::from_le_bytes([c0, c1, c2, c3]),
        body: &bytes[HEADER..],
    })
}

impl<'a> Envelope<'a> {
    /// The body, when it matches the header's CRC-32 (else [`Refusal::Check`]).
    pub fn body(&self) -> Result<&'a [u8], Refusal> {
        if crc32(self.body) == self.crc { Ok(self.body) } else { Err(Refusal::Check) }
    }
}

#[cfg(test)]
mod tests;
