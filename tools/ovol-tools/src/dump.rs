//! `ovol-tools dump <ovol>`: every entry of every volume read back and checked (read check, unpacking,
//! content hash), and every record decoded. Read only.
//!
//! * `E2  volume  id  kind  sub  storage  level  unpacked  sha256  state`: `state` ok / ERR;
//! * `R2  volume  id  kind  sub  fields`: SHA-256 of the record's `Debug` text;
//! * `X2  volume  files  entries  ids  generation  rebuilt`;
//! * `I2  volume  incomplete`: a volume whose install did not finish.

use std::fmt::{Debug, Write as _};
use std::path::Path;

use ovol::compression::{header, unpack};
use ovol::format::sha256;
use ovol::io::Ovol;
use ovol::models::container::header::Storage;
use ovol::models::container::kind::Kind;
use ovol::models::records::{self as b, Record};
use sha2::{Digest, Sha256};

use crate::hex;

struct HashText(Sha256);

impl std::fmt::Write for HashText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.update(s.as_bytes());
        Ok(())
    }
}

/// The record through `Record::decode_version` (a kind version with no reader is an `ERR`).
fn fields<T: Record + Debug>(version: u32, u: &[u8]) -> Result<String, String> {
    let v = T::decode_version(version, u).map_err(|e| e.to_string())?;
    let mut h = HashText(Sha256::new());
    write!(h, "{v:?}").map_err(|e| e.to_string())?;
    Ok(hex(&h.0.finalize()))
}

fn record(kind: Option<Kind>, version: u32, u: &[u8]) -> Option<Result<String, String>> {
    let v = version;
    Some(match kind? {
        Kind::Car => fields::<b::car::Car>(v, u),
        Kind::Course => fields::<b::course::Course>(v, u),
        Kind::Cell => fields::<b::course::Cell>(v, u),
        Kind::Physics => fields::<b::course::Physics>(v, u),
        Kind::RaceLines => fields::<b::race_lines::RaceLines>(v, u),
        Kind::TexSet => fields::<b::texture::TexSet>(v, u),
        Kind::Origin => fields::<b::origin::Origin>(v, u),
        Kind::Codes => fields::<b::codes::Codes>(v, u),
        Kind::Edits => fields::<b::meta::Edits>(v, u),
        Kind::FieldDefs => fields::<b::meta::FieldDefs>(v, u),
        Kind::PartKinds => fields::<b::meta::PartKinds>(v, u),
        Kind::Makers => fields::<b::meta::Makers>(v, u),
        Kind::Catalog => fields::<b::catalog::Catalog>(v, u),
        Kind::Event => fields::<b::event::Event>(v, u),
        Kind::License => fields::<b::event::License>(v, u),
        Kind::Award => fields::<b::event::Award>(v, u),
        Kind::Ui2d => fields::<b::ui2d::Ui2d>(v, u),
        Kind::EngineSound => fields::<b::engine_sound::EngineSound>(v, u),
        Kind::UsedLots => fields::<b::used_lots::UsedLots>(v, u),
        Kind::Gt2Classic => fields::<b::gt2_classic::Gt2Classic>(v, u),
        Kind::Insert => fields::<b::insert::Insert>(v, u),
        Kind::League => fields::<b::league::League>(v, u),
        Kind::EventPlan => fields::<b::league::EventPlan>(v, u),
        Kind::EventWords => fields::<b::league::EventWords>(v, u),
        Kind::Source => return None,
    })
}

pub fn run(root: &Path) -> bool {
    let o = match Ovol::open(root) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return false;
        }
    };
    let mut ok = true;
    for i in &o.incomplete {
        println!(
            "I2\t{}\tincomplete",
            i.dir
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned())
        );
        eprintln!("{i}");
        ok = false;
    }
    for (name, v) in &o.volumes {
        let idx = &v.index;
        println!(
            "X2\t{}\t{}\t{}\t{}\t{}\t{}",
            name.dir(),
            idx.files().len(),
            idx.len(),
            idx.ids(),
            idx.generation(),
            v.rebuilt.is_some()
        );
        for i in 0..idx.len() {
            let r = idx.row(i);
            let id = idx.id(r.id);
            let head = format!("{}\t{id}\t{:08x}\t{}", name.dir(), r.kind, r.sub);
            let got = v.read_row(&r).map_err(|e| e.to_string()).and_then(|rd| {
                let h = header(&rd.bytes).map_err(|e| e.0)?;
                let u = unpack(&rd.bytes).map_err(|e| e.0)?;
                (sha256(&u) == r.sha_unpacked && u.len() as u64 == r.unpacked)
                    .then_some((h, u))
                    .ok_or("hash".to_string())
            });
            match got {
                Ok((h, u)) => {
                    let st = if h.storage == Storage::AsIs { "asis" } else { "zstd" };
                    println!(
                        "E2\t{head}\t{st}\t{}\t{}\t{}\tok",
                        h.level,
                        r.unpacked,
                        hex(&r.sha_unpacked)
                    );
                    match record(Kind::from_tag(r.kind), r.kind_version, &u) {
                        Some(Ok(f)) => println!("R2\t{head}\t{f}"),
                        Some(Err(e)) => {
                            eprintln!("{head}: {e}");
                            println!("R2\t{head}\tERR");
                            ok = false;
                        }
                        None => {}
                    }
                }
                Err(e) => {
                    eprintln!("{head}: {e}");
                    println!("E2\t{head}\t-\t-\t{}\t{}\tERR", r.unpacked, hex(&r.sha_unpacked));
                    ok = false;
                }
            }
        }
    }
    ok
}
