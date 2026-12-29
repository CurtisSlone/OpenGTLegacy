//! Disc files an install stores: where a file of a disc part is, and its bytes.
//!
//! An install keeps each part of a disc under a content ID with `-disc-` in it. The part's `Origin` record lists the
//! part's files by name; a file's number in that list is the sub key of its source entry.

use std::io;

use ovol::io::{Ovol, Volume};
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::engine_sound::BankSource;
use ovol::models::records::origin::Origin;
use ovol::models::records::{Record, RecordError};

/// The GT2 install's own origin: its `found_on` names the disc whose parts the install holds.
const GT2_INSTALL: &str = "gt2-install";

/// The key of entry `sub` of `kind` under content ID `id`.
pub(crate) fn key(id: &str, kind: Kind, sub: u32) -> Key {
    Key { id: id.to_string(), kind: kind.tag(), sub }
}

/// Which disc part a file is looked for in, and how strictly.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Part<'a> {
    /// The GT2 install's part of this name, of the disc its install record names. Without a GT2 install there is
    /// nothing to find; with one, a missing part or file is an error.
    Gt2(&'a str),
    /// Any title's: each part whose content ID ends in this, in the volumes' order. A part without the file is
    /// passed over.
    Ending(&'a str),
}

/// Where records and stored files are read from: a whole install, or one of its volumes.
trait Store {
    fn record<T: Record>(&self, key: &Key) -> Option<Result<T, RecordError>>;
    fn bytes(&self, key: &Key) -> Option<io::Result<Vec<u8>>>;
}

impl Store for Ovol {
    fn record<T: Record>(&self, key: &Key) -> Option<Result<T, RecordError>> {
        self.read_record(key)
    }

    fn bytes(&self, key: &Key) -> Option<io::Result<Vec<u8>>> {
        self.unpacked(key)
    }
}

impl Store for Volume {
    fn record<T: Record>(&self, key: &Key) -> Option<Result<T, RecordError>> {
        self.read_record(key)
    }

    fn bytes(&self, key: &Key) -> Option<io::Result<Vec<u8>>> {
        self.unpacked(key)
    }
}

/// What a part does not have.
enum Missing {
    Part,
    File,
}

/// The number of file `name` in the disc part `id`.
fn number(s: &impl Store, id: &str, name: &str) -> Result<Result<u32, Missing>, String> {
    let Some(origin) = s.record::<Origin>(&key(id, Kind::Origin, 0)) else { return Ok(Err(Missing::Part)) };
    let origin = origin.map_err(|e| format!("{id}: {e}"))?;
    let Some(file) = origin.inputs.iter().position(|i| i.name == name) else { return Ok(Err(Missing::File)) };
    Ok(Ok(u32::try_from(file).map_err(|_| "too many files")?))
}

/// The content ID of the GT2 disc part `part` for a disc identity: `SCUS-94488#6c284791` and `cd` give
/// `gt2-disc-scus944886c284791-cd`.
fn gt2_part_id(identity: &str, part: &str) -> String {
    let disc: String = identity.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    format!("gt2-disc-{disc}-{part}")
}

/// Where the GT2 install `o` keeps file `name` of its disc part `part`: the part's content ID and the file's number.
/// Ok(None): `o` is no GT2 install. A missing part or file is an error.
pub(crate) fn gt2_place(o: &Ovol, part: &str, name: &str) -> Result<Option<(String, u32)>, String> {
    let Some(install) = o.read_record::<Origin>(&key(GT2_INSTALL, Kind::Origin, 0)) else { return Ok(None) };
    let install = install.map_err(|e| format!("{GT2_INSTALL}: {e}"))?;
    let disc = install.found_on.first().ok_or_else(|| format!("{GT2_INSTALL}: no disc"))?;
    let id = gt2_part_id(&disc.disc, part);
    match number(o, &id, name)? {
        Ok(file) => Ok(Some((id, file))),
        Err(Missing::Part) => Err(format!("{id}: not installed")),
        Err(Missing::File) => Err(format!("{id}: no {name}")),
    }
}

/// File `name` of disc part `part` in install `o`: where it is and its bytes. Ok(None): nothing to find
/// ([`Part`] says when that is no error).
pub(crate) fn stored(o: &Ovol, part: Part, name: &str) -> Result<Option<(BankSource, Vec<u8>)>, String> {
    let found = |id: &str, file, bytes| (BankSource { part: id.to_string(), file, offset: 0, data: 0 }, bytes);
    match part {
        Part::Gt2(part) => {
            let Some((id, file)) = gt2_place(o, part, name)? else { return Ok(None) };
            let bytes = o.bytes(&key(&id, Kind::Source, file)).ok_or_else(|| format!("{name}: not installed"))?;
            Ok(Some(found(&id, file, bytes.map_err(|e| format!("{name}: {e}"))?)))
        }
        Part::Ending(part) => {
            for (_, v) in &o.volumes {
                let ids = (0..v.index.ids() as u32).map(|n| v.index.id(n));
                for id in ids.filter(|id| id.contains("-disc-") && id.ends_with(part)) {
                    let Ok(file) = number(v, id, name)? else { continue };
                    let Some(bytes) = v.bytes(&key(id, Kind::Source, file)) else { continue };
                    return Ok(Some(found(id, file, bytes.map_err(|e| format!("{name}: {e}"))?)));
                }
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests;
