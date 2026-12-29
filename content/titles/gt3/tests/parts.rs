//! GT3's installer step 2 (disc parts) on the player's disc, compared with a converted OVol (run with `--ignored`;
//! needs the disc image and the OVol, both read only): `GT3_DISC` (the PAL image), `GT3_OVOL` (default
//! `~/.cache/gt-legacy/ovol-v2-1203b`). The installed folder's step 2 test is in `installed.rs`.
//!
//! `cargo test --release -p title-gt3 --test parts -- --ignored --nocapture`

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use ovol::format::sha256;
use title_disc::image::Image;
use ovol::io::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::origin::Origin;
use title_gt3::parts;
use title_gt3::vol::Gt3Disc;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn disc_path() -> PathBuf {
    std::env::var_os("GT3_DISC")
        .map(PathBuf::from)
        .expect("set GT3_DISC to the disc image")
}

fn reference() -> Volume {
    let root = std::env::var_os("GT3_OVOL")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".cache/gt-legacy/ovol-v2-1203b"));
    Volume::open(&root.join("gt3")).expect("the converted OVol's GT3 volume")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The reference's disc part ID in the earlier port (its disc identity was the serial alone).
fn legacy_part_id(part: &str) -> String {
    format!("gt3-disc-sces50294-{part}")
}

/// Step 2: every file of the disc in one part; the earlier port's adapter's 20 parts hold the same files in the same
/// order as the reference's, each source entry the same length and SHA-256 (a gzip member once inflated: the reference
/// stored it inflated); every file the reference kept with a car or course record is among its source entries.
#[test]
#[ignore = "needs a GT3 disc image and a converted OVol"]
fn step2_parts_match_the_converted_ovol() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt3 = Gt3Disc::open(&img).expect("GT3.VOL");
    let disc = parts::identity(&gt3).expect("identity");
    let all = parts::parts(&gt3);
    let files: usize = all.values().map(Vec::len).sum();
    println!("{disc}: {} parts, {files} files", all.len());
    let iso = img.files.len() - 1;
    let movies = gt3
        .members
        .keys()
        .filter(|p| p.split_once('/').is_some_and(|(d, _)| d == parts::STREAM))
        .count();
    assert_eq!(
        files,
        gt3.members.len() - movies + 1 + iso,
        "every file but the movies in one part"
    );
    let names: BTreeSet<&String> = all.values().flatten().collect();
    assert_eq!(names.len(), files, "a file in two parts");

    let v = reference();
    // every reference source entry's (length, SHA-256), and the earlier port's disc parts
    let mut sources: BTreeSet<(u64, [u8; 32])> = BTreeSet::new();
    let mut legacy: BTreeMap<String, Vec<(u64, [u8; 32])>> = BTreeMap::new();
    for i in 0..v.index.len() {
        let r = v.index.row(i);
        if r.kind != Kind::Source.tag() {
            continue;
        }
        sources.insert((r.unpacked, r.sha_unpacked));
        let id = v.index.id(r.id);
        if let Some(p) = id.strip_prefix("gt3-disc-sces50294-") {
            let e = legacy.entry(p.to_string()).or_default();
            if e.len() <= r.sub as usize {
                e.resize(r.sub as usize + 1, (0, [0; 32]));
            }
            e[r.sub as usize] = (r.unpacked, r.sha_unpacked);
        }
    }
    assert_eq!(legacy.len(), 20, "the reference's disc parts");

    let (mut same, mut inflated, mut kept, mut new) = (0usize, 0usize, 0usize, BTreeMap::<&str, usize>::new());
    for (part, list) in &all {
        let Some(want) = legacy.get(part) else {
            // a part the earlier port's adapter did not write: its files are with the reference's car and course
            // records, or new (the disc's modules, the volume header)
            for n in list {
                let b = parts::contents(&gt3, n).unwrap_or_else(|e| panic!("{n}: {}", e.0));
                if sources.contains(&(b.len() as u64, sha256(&b))) {
                    kept += 1;
                } else {
                    *new.entry(part.as_str()).or_default() += 1;
                    assert!(
                        [parts::CD, parts::VOL_TABLES].contains(&part.as_str()),
                        "{part} {n}: not in the reference"
                    );
                }
            }
            continue;
        };
        let k = Key {
            id: legacy_part_id(part),
            kind: Kind::Origin.tag(),
            sub: 0,
        };
        let o: Origin = decode_blocks(&v.unpacked(&k).expect("origin").expect("origin bytes"), &k.id).expect("origin");
        let theirs: Vec<&str> = o.inputs.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            list.iter().map(String::as_str).collect::<Vec<_>>(),
            theirs,
            "{part}: file names and order"
        );
        assert_eq!(want.len(), list.len(), "{part}: source entries");
        for (n, (len, sha)) in list.iter().zip(want) {
            let stored = parts::file(&gt3, n).unwrap_or_else(|e| panic!("{n}: {}", e.0));
            if stored.len() as u64 == *len && sha256(&stored) == *sha {
                same += 1;
                continue;
            }
            let b = parts::contents(&gt3, n).unwrap_or_else(|e| panic!("{n}: {}", e.0));
            assert!(
                b.len() as u64 == *len && sha256(&b) == *sha,
                "{part} {n}: {} bytes {} (inflated {}), the reference {len} {}",
                stored.len(),
                &hex(&sha256(&stored))[..12],
                b.len(),
                &hex(sha)[..12]
            );
            inflated += 1;
        }
    }
    println!(
        "legacy parts: {same} entries identical, {inflated} gzip members identical once inflated; \
         other parts: {kept} files among the reference's car and course sources, new {new:?}"
    );
}
