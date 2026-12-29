use super::*;

/// A tiny 2048-byte image: PVD at 16, root directory at 18 with one file at 20.
fn tiny() -> Vec<u8> {
    let mut img = vec![0u8; 22 * 2048];
    let pvd = 16 * 2048;
    img[pvd] = 1;
    img[pvd + 1..pvd + 6].copy_from_slice(b"CD001");
    img[pvd + 40..pvd + 43].copy_from_slice(b"GT2");
    let rec = |lba: u32, size: u32, flags: u8, name: &[u8]| {
        let n = 33 + name.len() + (1 - name.len() % 2);
        let mut r = vec![0u8; n];
        r[0] = n as u8;
        r[2..6].copy_from_slice(&lba.to_le_bytes());
        r[10..14].copy_from_slice(&size.to_le_bytes());
        r[25] = flags;
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r
    };
    let root = rec(18, 2048, 2, &[0]);
    img[pvd + 156..pvd + 156 + root.len()].copy_from_slice(&root);
    let mut dir = Vec::new();
    dir.extend(rec(18, 2048, 2, &[0]));
    dir.extend(rec(18, 2048, 2, &[1]));
    dir.extend(rec(20, 5, 0, b"A.TXT;1"));
    img[18 * 2048..18 * 2048 + dir.len()].copy_from_slice(&dir);
    img[20 * 2048..20 * 2048 + 5].copy_from_slice(b"hello");
    img
}

#[test]
fn iso_root_file() {
    let dir = std::env::temp_dir().join(format!("ovol-image-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("t.iso");
    std::fs::write(&p, tiny()).unwrap();
    let img = Image::open(&p).unwrap();
    assert_eq!(img.layout, Layout::User);
    assert_eq!(img.volume_id, "GT2");
    assert_eq!(img.paths(), vec!["A.TXT".to_string()]);
    assert_eq!(img.file("A.TXT").unwrap(), b"hello");
    assert_eq!(img.range("A.TXT", 1, 3).unwrap(), b"ell");
    std::fs::remove_dir_all(&dir).unwrap();
}
