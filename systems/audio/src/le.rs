//! Little-endian fields of a file's bytes, read with a bounds check.

/// The `N` bytes at `at`.
pub(crate) fn bytes<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N], String> {
    b.get(at..).and_then(|b| b.first_chunk::<N>()).copied().ok_or_else(|| format!("cut at {at:#x}"))
}

/// The u16 at `at`.
pub(crate) fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    bytes(b, at).map(u16::from_le_bytes)
}

/// The u32 at `at`.
pub(crate) fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    bytes(b, at).map(u32::from_le_bytes)
}
