//! `ovol-tools kind <ovol> <tag>`: every entry of one kind, unpacked, one line each:
//! `volume  id  sub  data` with the data as text (newlines shown as `\n`). For looking at the kinds carried as
//! bytes (JSON or text). Read only.

use std::path::Path;

use ovol::compression::unpack;
use ovol::io::Ovol;

pub fn run(root: &Path, tag: &str) -> Result<(), String> {
    let t: [u8; 4] = tag
        .as_bytes()
        .try_into()
        .map_err(|_| format!("tag {tag:?}: four ASCII bytes"))?;
    let want = u32::from_be_bytes(t);
    let o = Ovol::open(root).map_err(|e| e.to_string())?;
    for (name, v) in &o.volumes {
        let idx = &v.index;
        for i in 0..idx.len() {
            let r = idx.row(i);
            if r.kind != want {
                continue;
            }
            let rd = v.read_row(&r).map_err(|e| e.to_string())?;
            let u = unpack(&rd.bytes).map_err(|e| e.0)?;
            let s = String::from_utf8_lossy(&u).replace('\n', "\\n");
            println!("{}\t{}\t{}\t{s}", name.dir(), idx.id(r.id), r.sub);
        }
    }
    Ok(())
}
