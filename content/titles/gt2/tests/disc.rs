//! GT2 read straight from a disc image (run with `--ignored`; needs the player's disc, read only):
//! `GT2_DISC` (the US Simulation v1.0 image). With `GT2_EXTRACT` (a folder of the volume's members,
//! skipped if not set), every member must match its extracted file.

use std::path::PathBuf;

use title_disc::disc::DiscFiles;
use title_disc::image::Image;
use title_gt2::vol::Gt2Disc;

fn disc_path() -> PathBuf {
    std::env::var_os("GT2_DISC")
        .map(PathBuf::from)
        .expect("set GT2_DISC to the disc image")
}

#[test]
#[ignore = "needs a GT2 disc image"]
fn disc_volume_reads() {
    let img = Image::open(&disc_path()).expect("disc image");
    let gt2 = Gt2Disc::open(&img).expect("GT2.VOL");
    println!("{} members, {} unnamed entries", gt2.members.len(), gt2.unnamed.len());
    assert!(gt2.members.contains_key("carparam/usa_gtmode_data.dat.gz"));
    assert!(gt2.paths().iter().any(|p| p == "SCUS_944.88" || p == "SCUS_944.55"));

    let raw = std::env::var_os("GT2_EXTRACT")
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    if let Some(raw) = raw {
        let mut same = 0;
        for (p, m) in &gt2.members {
            let want = std::fs::read(raw.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
            let got = gt2.file(p).expect("member bytes");
            assert_eq!(got.len() as u64, m.size, "{p}");
            assert!(got == want, "{p}: differs from the extract");
            same += 1;
        }
        println!("{same} members identical to {}", raw.display());
    }

    let db = title_gt2::rows::open(&gt2).expect("car database from the disc");
    println!("car database: {} cars", db.cars.len());
    assert!(!db.cars.is_empty());
}
