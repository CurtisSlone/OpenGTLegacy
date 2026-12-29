//! Every sample instance named by every layout reads back exactly through the generated readers. Samples are
//! game data, kept outside the repository; a layout whose samples are not on this machine is listed, not failed.

use std::path::Path;

#[test]
fn samples_read_back() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("layouts");
    let layouts = layout_check::load_dir(&dir).expect("layouts load");
    let (mut read, mut missing) = (0usize, Vec::new());
    for l in &layouts {
        let Ok(files) = std::fs::read_dir(&l.samples) else {
            missing.push(l.name.clone());
            continue;
        };
        for f in files.flatten() {
            let b = std::fs::read(f.path()).expect("sample read");
            match title_gt4::layouts::read_all(&l.name, &b) {
                Some(Ok(n)) => read += n,
                Some(Err(e)) => panic!("{} {}: {}", l.name, f.path().display(), e.0),
                None => panic!("{}: no reader", l.name),
            }
        }
    }
    eprintln!(
        "{} layouts, {read} instances read back; samples not here: {missing:?}",
        layouts.len()
    );
}
