//! GT4 read straight from a disc image (run with `--ignored`; needs the player's disc, read only): `GT4_DISC`
//! (the NTSC-U image). With `GT4_ORACLE` (default: the Python reader's
//! listing `~/.cache/gt-legacy/decode/gt4/vol-oracle/members.tsv`, skipped if absent: volume, path, packed, page,
//! stored, size, SHA-256 stored, SHA-256 inflated), every member must match its line; `GT4_SAMPLE=<n>` hashes every
//! n-th member only.

use std::path::PathBuf;

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use sha2::{Digest, Sha256};
use title_gt4::vol::Gt4Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT4_DISC")
        .map(PathBuf::from)
        .expect("set GT4_DISC to the disc image")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
#[ignore = "needs a GT4 disc image"]
fn disc_volume_reads() {
    let img = Image::open(&disc_path()).expect("disc image");
    assert!(img.files.contains_key("GT4L1.VOL"), "the second layer's volume");
    let gt4 = Gt4Disc::open(&img).expect("GT4.VOL");
    let packed = gt4.members.values().filter(|m| m.packed).count();
    let l1 = gt4.members.keys().filter(|p| p.starts_with("GT4L1.VOL/")).count();
    println!(
        "{} members ({packed} compressed, {l1} on the second layer), {} directories",
        gt4.members.len(),
        gt4.dirs.len()
    );
    assert!(gt4.paths().iter().any(|p| p == "SCUS_973.28"));
    assert!(gt4.paths().iter().any(|p| p.starts_with(title_gt4::rows::SPECDB)));
    assert!(
        gt4.file("vol/GT4.VOL.toc")
            .is_some_and(|h| h[..4] == title_gt4::vol::MAGIC)
    );

    let oracle = std::env::var_os("GT4_ORACLE").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/gt-legacy/decode/gt4/vol-oracle/members.tsv")
    });
    if oracle.is_file() {
        let every: usize = std::env::var("GT4_SAMPLE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1)
            .max(1);
        let text = std::fs::read_to_string(&oracle).unwrap();
        let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(lines.len(), gt4.members.len(), "member count");
        let (mut same, mut stored, mut inflated) = (0usize, 0u64, 0u64);
        for (i, f) in lines.iter().enumerate() {
            let p = format!("{}/{}", f[0], f[1]);
            let m = gt4.members.get(&p).unwrap_or_else(|| panic!("{p}: not in the volume"));
            assert_eq!(m.packed, f[2] == "1", "{p} packed");
            assert_eq!(m.page.to_string(), f[3], "{p} page");
            assert_eq!(m.stored.to_string(), f[4], "{p} stored");
            assert_eq!(m.size.to_string(), f[5], "{p} size");
            if i % every != 0 {
                continue;
            }
            let b = gt4.file(&p).expect("member bytes");
            assert_eq!(hex(&Sha256::digest(&b)), f[6], "{p}: stored bytes differ");
            if m.packed {
                let d = gt4.contents(&p).unwrap_or_else(|e| panic!("{p}: {}", e.0));
                assert_eq!(hex(&Sha256::digest(&d)), f[7], "{p}: inflated bytes differ");
                inflated += d.len() as u64;
            }
            same += 1;
            stored += b.len() as u64;
        }
        println!(
            "{same} members identical to {} ({stored} bytes stored, {inflated} inflated)",
            oracle.display()
        );
    }

    let tables = gt4
        .paths()
        .iter()
        .filter(|p| p.starts_with(title_gt4::rows::SPECDB) && p.ends_with(".dbt"))
        .count();
    let db = title_gt4::rows::open(&gt4).expect("SpecDB from the disc");
    println!("SpecDB: {tables} tables, {} no layout names", db.unnamed.len());
    assert!(tables >= 50);
    assert!(db.rows.repeated.is_empty());
}
