//! A title's career records written as one content file ([`FILE`]): each record and its origin under its own ID.

use std::io;

use ovol::compression::store_many;
use ovol::format::codec::{Codec, encode_blocks};
use ovol::format::sha256;
use ovol::io::write::Installer;
use ovol::models::container::entry::Stored;
use ovol::models::container::file::Contents;
use ovol::models::container::header::LEVEL_INSTALL;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records::event::{Award, Event, FILE, License};
use ovol::models::records::origin::Origin;

/// What a title's installer has to write.
#[derive(Clone, Copy, Debug)]
pub struct Career<'a> {
    pub events: &'a [Event],
    pub licenses: &'a [License],
    pub awards: &'a [Award],
}

/// Writes `career` with `inst`; `origin` gives the origin of the record with an ID. Returns the file's entries and its
/// size in bytes.
pub fn put(
    inst: &Installer,
    career: Career<'_>,
    origin: &dyn Fn(&str) -> Origin,
    threads: usize,
) -> io::Result<(usize, u64)> {
    let mut data: Vec<(&str, Kind, Vec<u8>)> = Vec::new();
    for e in career.events {
        data.push((&e.id, Kind::Event, encoded(&e.id, e)?));
    }
    for l in career.licenses {
        data.push((&l.id, Kind::License, encoded(&l.id, l)?));
    }
    for a in career.awards {
        data.push((&a.id, Kind::Award, encoded(&a.id, a)?));
    }
    let origins: Vec<_> =
        data.iter().map(|(id, ..)| Ok((*id, Kind::Origin, encoded(id, &origin(id))?))).collect::<io::Result<_>>()?;
    data.extend(origins);
    let raw: Vec<&[u8]> = data.iter().map(|d| d.2.as_slice()).collect();
    let packed = store_many(&raw, LEVEL_INSTALL, threads).map_err(|e| bad(FILE, e))?;
    let mut c = Contents::new();
    for ((id, kind, d), bytes) in data.iter().zip(packed) {
        let key = Key { id: (*id).into(), kind: kind.tag(), sub: 0 };
        let stored = Stored {
            kind_version: kind.version(),
            bytes,
            unpacked: d.len() as u64,
            sha_unpacked: sha256(d),
        };
        if c.insert(key, stored).is_some() {
            return Err(bad(id, "two records with one content ID"));
        }
    }
    let size = inst.put(FILE, &c)?;
    Ok((c.len(), size))
}

fn bad(what: &str, e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{what}: {e}"))
}

fn encoded<T: Codec>(id: &str, v: &T) -> io::Result<Vec<u8>> {
    encode_blocks(v).map_err(|e| bad(id, e.0))
}
