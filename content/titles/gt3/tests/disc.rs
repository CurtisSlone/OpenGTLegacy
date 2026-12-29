//! GT3 read straight from a disc image (run with `--ignored`; needs the player's disc, read only): `GT3_DISC`
//! (the PAL image). With `GT3_EXTRACT` (default: the earlier port's extract
//! `~/.cache/gt3/extract`, skipped if absent), every member must match its manifest line (record, flags, sector,
//! size, extent) and its SHA-256 (of the inflated bytes); `GT3_SAMPLE=<n>` hashes every n-th member only.

use std::path::PathBuf;

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use sha2::{Digest, Sha256};
use title_gt3::vol::{Gt3Disc, Inflated, inflate};

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
#[ignore = "needs a GT3 disc image"]
fn disc_volume_reads() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let gz = gt3.members.values().filter(|m| m.gzip()).count();
    println!(
        "{} members ({gz} gzip), {} directories",
        gt3.members.len(),
        gt3.dirs.len()
    );
    assert!(gt3.members.contains_key("database/paramdb_eu.db"));
    assert!(gt3.members.contains_key("courses/EU/L_akasaka1"));
    assert!(gt3.paths().iter().any(|p| p == "CORE.GT3"));
    assert!(gt3.file("vol/header").is_some_and(|h| h[..4] == title_gt3::vol::MAGIC));

    let raw = std::env::var_os("GT3_EXTRACT")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt3/extract"));
    let manifest = raw.join("manifest.json");
    if manifest.is_file() {
        let every: usize = std::env::var("GT3_SAMPLE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1)
            .max(1);
        let man: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        let files = man["files"].as_array().unwrap();
        assert_eq!(files.len(), gt3.members.len(), "member count");
        assert_eq!(
            man["directories"].as_array().unwrap().len(),
            gt3.dirs.len(),
            "directory count"
        );
        let (mut same, mut bytes, mut stored) = (0usize, 0u64, 0u64);
        for (i, f) in files.iter().enumerate() {
            let p = f["path"].as_str().unwrap();
            let m = gt3.members.get(p).unwrap_or_else(|| panic!("{p}: not in the volume"));
            assert_eq!(u64::from(m.record), f["record"].as_u64().unwrap(), "{p} record");
            assert_eq!(u64::from(m.flags), f["flags"].as_u64().unwrap(), "{p} flags");
            assert_eq!(m.offset / 2048, f["sector"].as_u64().unwrap(), "{p} sector");
            assert_eq!(m.size, f["size"].as_u64().unwrap(), "{p} size");
            assert_eq!(m.extent, f["extent"].as_u64().unwrap(), "{p} extent");
            if i % every != 0 {
                continue;
            }
            let b = gt3.file(p).expect("member bytes");
            assert_eq!(gt3.size(p), Some(b.len() as u64), "{p}: size and bytes differ");
            let data = if m.gzip() {
                let (d, end) = inflate(&b).unwrap_or_else(|e| panic!("{p}: {}", e.0));
                assert_eq!(end, b.len(), "{p}: the stream ends at {end}, the member at {}", b.len());
                // past the stream, the extent holds zeros only
                let pad = img
                    .range("GT3.VOL", m.offset + end as u64, (m.extent - end as u64) as usize)
                    .unwrap();
                assert!(pad.iter().all(|&x| x == 0), "{p}: nonzero bytes after the stream");
                d
            } else {
                b.clone()
            };
            assert_eq!(
                hex(&Sha256::digest(&data)),
                f["sha256"].as_str().unwrap(),
                "{p}: differs from the extract"
            );
            same += 1;
            bytes += data.len() as u64;
            stored += b.len() as u64;
        }
        println!(
            "{same} members identical to {} ({bytes} bytes; {stored} stored)",
            manifest.display()
        );
    }

    let files = Inflated(&gt3);
    let db = title_gt3::rows::open(&files).expect("paramdb from the disc");
    println!("paramdb: {} cars", db.cars.len());
    assert!(!db.cars.is_empty());
    let roots = title_gt3::rows::course_roots(&files, &["courses/EU/L_akasaka1".to_string()]).expect("course roots");
    println!(
        "courses/EU/L_akasaka1: {} root(s), runway {} bytes",
        roots.len(),
        roots.first().map_or(0, |r| r.file.len())
    );
    assert_eq!(roots.len(), 1);
}
