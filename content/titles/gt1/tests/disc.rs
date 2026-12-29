//! GT1 read straight from a disc image (run with `--ignored`; needs the player's disc, read only): `GT1_IMAGE`
//! (the US v1.1 image).
//!
//! * Step 1: with `GT1_EXTRACT` (default `~/.cache/gt1/disc/files`, the earlier port's psx-extract unpack; skipped if
//!   absent), every file must equal its extracted file, and the extract must hold no file the disc reader lacks.
//! * Step 2: with `GT1_REFERENCE` (default `~/.cache/gt-legacy/ovol-v2-1203b/gt1`, the converted OVol; skipped if
//!   absent), every part's source entries must equal the reference's (ID, number, length, SHA-256), and the reference
//!   must hold no disc part the installer lacks.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ovol::format::codec::decode_blocks;
use ovol::format::sha256;
use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use ovol::io::read::Volume;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::origin::Origin;
use title_gt1::disc::Gt1Disc;
use title_gt1::parts;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn env_or(key: &str, default: PathBuf) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or(default)
}

fn image() -> Image {
    let p = std::env::var_os("GT1_IMAGE")
        .map(PathBuf::from)
        .expect("set GT1_IMAGE to the disc image");
    Image::open(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
#[ignore = "needs a GT1 disc image"]
fn disc_files_read() {
    let img = image();
    assert!(title_gt1::disc::is_gt1(&img));
    let gt1 = Gt1Disc::open(&img).expect("GT1 disc");
    println!("{} files, serial {}", gt1.files.len(), gt1.serial);
    assert!(gt1.paths().iter().any(|p| p == "MUSIC.DAT.xa"));
    for p in gt1.paths() {
        assert_eq!(gt1.size(&p), gt1.file(&p).map(|b| b.len() as u64), "{p}: size");
    }
    let c = gt1.range("CARINF.DAT", 100, 50).expect("range");
    assert_eq!(c, gt1.file("CARINF.DAT").expect("CARINF")[100..150]);

    let ex = env_or("GT1_EXTRACT", home().join(".cache/gt1/disc/files"));
    if !ex.is_dir() {
        println!("no extract at {}: compare skipped", ex.display());
        return;
    }
    let mut bytes = 0u64;
    for p in gt1.paths() {
        let want = std::fs::read(ex.join(&p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let got = gt1.file(&p).expect("file bytes");
        assert!(got == want, "{p}: differs from the extract");
        bytes += got.len() as u64;
    }
    let extra: Vec<String> = std::fs::read_dir(&ex)
        .expect("extract folder")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !gt1.files.contains_key(n))
        .collect();
    assert!(extra.is_empty(), "extract files the reader lacks: {extra:?}");
    println!(
        "{} files ({bytes} bytes) identical to {}",
        gt1.files.len(),
        ex.display()
    );
}

#[test]
#[ignore = "needs a GT1 disc image"]
fn disc_parts_match_the_converted_ovol() {
    let img = image();
    let gt1 = Gt1Disc::open(&img).expect("GT1 disc");
    let disc = parts::identity(&gt1);
    println!("identity {disc}");
    let reference = env_or("GT1_REFERENCE", home().join(".cache/gt-legacy/ovol-v2-1203b/gt1"));
    if !reference.is_dir() {
        println!("no reference OVol at {}: compare skipped", reference.display());
        return;
    }
    let vol = Volume::open(&reference).expect("reference volume");
    // The reference's disc parts: id -> source entries (number, length, SHA-256).
    let mut want: BTreeMap<String, Vec<(u32, u64, [u8; 32])>> = BTreeMap::new();
    for i in 0..vol.index.len() {
        let r = vol.index.row(i);
        let id = vol.index.id(r.id);
        if id.starts_with("gt1-disc-") && r.kind == Kind::Source.tag() {
            want.entry(id.to_string())
                .or_default()
                .push((r.sub, r.unpacked, r.sha_unpacked));
        }
    }
    let (mut entries, mut origins_same) = (0usize, 0usize);
    let mut got_ids = Vec::new();
    for part in parts::parts(&gt1) {
        let id = parts::part_id(&disc, &part);
        let files = parts::part_files(&gt1, &part).expect("part files");
        let got: Vec<(u32, u64, [u8; 32])> = files
            .iter()
            .enumerate()
            .map(|(k, (_, b))| (k as u32, b.len() as u64, sha256(b)))
            .collect();
        let w = want.get(&id).unwrap_or_else(|| panic!("{id}: not in the reference"));
        assert_eq!(&got, w, "{id}: source entries differ");
        entries += got.len();
        // The origin: the same input names and found-on as the reference's (the tool is the game's own; the v1
        // converter also wrote each input's SHA-256, which installers leave out).
        let o = vol
            .unpacked(&Key {
                id: id.clone(),
                kind: Kind::Origin.tag(),
                sub: 0,
            })
            .expect("origin")
            .expect("read");
        let o: Origin = decode_blocks(&o, "origin").expect("decode");
        let mine = title_gt1::install::origin(&disc, &part, &files);
        let names = |o: &Origin| o.inputs.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        if names(&o) == names(&mine) && o.found_on == mine.found_on {
            origins_same += 1;
        } else {
            println!("{id}: origin differs: {:?} {:?}", o.inputs, o.found_on);
        }
        got_ids.push(id);
    }
    let missing: Vec<&String> = want.keys().filter(|k| !got_ids.contains(k)).collect();
    assert!(missing.is_empty(), "reference parts the installer lacks: {missing:?}");
    let n = got_ids.len();
    println!("{n} parts, {entries} source entries identical; {origins_same} origins name the same inputs and disc");
    assert_eq!(origins_same, got_ids.len());
}
