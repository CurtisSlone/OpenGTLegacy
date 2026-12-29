use super::*;

/// A gzip member of `data` in one stored deflate block (the reader checks no CRC or size).
fn stored(data: &[u8]) -> Vec<u8> {
    let mut v = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3];
    let n = data.len() as u16;
    v.push(1);
    v.extend_from_slice(&n.to_le_bytes());
    v.extend_from_slice(&(!n).to_le_bytes());
    v.extend_from_slice(data);
    v.extend_from_slice(&[0; 8]);
    v
}

#[test]
fn members_back_to_back() {
    let mut f = stored(b"first");
    f.extend([0u8; 5]);
    f.extend(stored(b"second member"));
    f.extend([0u8; 16]);
    let m = gunzip_members(&f).expect("members");
    assert_eq!(m, vec![b"first".to_vec(), b"second member".to_vec()]);
    assert_eq!(gunzip(&f).expect("first"), b"first");
}

#[test]
fn not_gzip_is_an_error() {
    assert!(gunzip_members(b"abc").is_err());
}
