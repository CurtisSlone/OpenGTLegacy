//! The opened OVol: every entry of every volume in one list, read and decoded on demand. Read only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ovol::compression::unpack;
use ovol::format::tree::Node;
use ovol::io::Ovol;
use ovol::models::container::index::Row;
use ovol::models::container::key::Key;
use ovol::models::container::kind::Kind;
use ovol::models::records;

/// Source files bigger than this are shown only in part.
pub const HEX_WHOLE: u64 = 64 << 20;
/// How much of a bigger source file is shown.
pub const HEX_PART: usize = 4 << 20;

/// One entry.
pub struct Entry {
    /// Its volume's position in [`Library::volumes`].
    pub vol: usize,
    /// Its row in the volume's index.
    pub row: usize,
    /// The content ID.
    pub id: String,
    /// The kind (None: a tag this build does not know).
    pub kind: Option<Kind>,
    /// The kind's tag.
    pub tag: u32,
    /// The sub number.
    pub sub: u32,
    /// Bytes unpacked.
    pub unpacked: u64,
    /// Bytes stored.
    pub stored: u64,
}

impl Entry {
    /// The kind's name, or its tag as text.
    pub fn kind_name(&self) -> String {
        self.kind.map_or_else(|| tag_text(self.tag), |k| k.name().to_string())
    }
}

/// A tag's four ASCII bytes.
pub fn tag_text(t: u32) -> String {
    t.to_be_bytes()
        .iter()
        .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
        .collect()
}

/// An entry read for viewing.
pub enum Shown {
    /// A typed record.
    Record(Node),
    /// A source file's bytes (all, or the first [`HEX_PART`]).
    Bytes { bytes: Vec<u8>, whole: bool },
}

/// The opened OVol.
pub struct Library {
    /// The OVol folder.
    pub root: PathBuf,
    ovol: Ovol,
    /// The volumes' folder names (`gt1` .. `meta`), in [`Ovol::volumes`] order.
    pub volumes: Vec<&'static str>,
    /// Every entry, by volume, then index order.
    pub entries: Vec<Entry>,
    /// Entries by content ID.
    pub by_id: HashMap<String, Vec<usize>>,
}

impl Library {
    /// Opens the OVol at `root` and lists its entries.
    pub fn open(root: &Path) -> Result<Library, String> {
        let ovol = Ovol::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
        let volumes = ovol.volumes.iter().map(|(n, _)| n.dir()).collect();
        let mut entries = Vec::new();
        let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
        for (vol, (_, v)) in ovol.volumes.iter().enumerate() {
            let idx = &v.index;
            for row in 0..idx.len() {
                let r = idx.row(row);
                let id = idx.id(r.id).to_string();
                by_id.entry(id.clone()).or_default().push(entries.len());
                entries.push(Entry {
                    vol,
                    row,
                    id,
                    kind: Kind::from_tag(r.kind),
                    tag: r.kind,
                    sub: r.sub,
                    unpacked: r.unpacked,
                    stored: r.len,
                });
            }
        }
        Ok(Library {
            root: root.to_path_buf(),
            ovol,
            volumes,
            entries,
            by_id,
        })
    }

    fn row(&self, i: usize) -> Row {
        let e = &self.entries[i];
        self.ovol.volumes[e.vol].1.index.row(e.row)
    }

    /// Entry `i`'s unpacked bytes, read-checked.
    pub fn unpacked(&self, i: usize) -> Result<Vec<u8>, String> {
        let v = &self.ovol.volumes[self.entries[i].vol].1;
        let rd = v.read_row(&self.row(i)).map_err(|e| e.to_string())?;
        unpack(&rd.bytes).map_err(|e| e.0)
    }

    /// Entry `i` as a record tree, or its bytes when the kind is stored as bytes.
    pub fn show(&self, i: usize) -> Result<Shown, String> {
        let e = &self.entries[i];
        let kind = e.kind.ok_or_else(|| format!("unknown kind {}", tag_text(e.tag)))?;
        if kind == Kind::Source && e.unpacked > HEX_WHOLE {
            let v = &self.ovol.volumes[e.vol].1;
            let key = Key {
                id: e.id.clone(),
                kind: e.tag,
                sub: e.sub,
            };
            let bytes = v
                .unpacked_range(&key, 0..HEX_PART)
                .ok_or("entry not found")?
                .map_err(|err| err.to_string())?;
            return Ok(Shown::Bytes { bytes, whole: false });
        }
        let u = self.unpacked(i)?;
        match records::tree(kind, self.row(i).kind_version, &u) {
            Some(r) => r.map(Shown::Record).map_err(|err| err.to_string()),
            None => Ok(Shown::Bytes { bytes: u, whole: true }),
        }
    }

    /// Entry `i` as a record tree only (None for bytes kinds).
    pub fn record(&self, i: usize) -> Option<Result<Node, String>> {
        let kind = self.entries[i].kind?;
        if kind == Kind::Source {
            return None;
        }
        let version = self.row(i).kind_version;
        Some(self.unpacked(i).and_then(|u| {
            records::tree(kind, version, &u)
                .ok_or("not a record".to_string())?
                .map_err(|e| e.to_string())
        }))
    }

    /// Where entry `i` sits: its file and offset.
    pub fn place(&self, i: usize) -> String {
        let r = self.row(i);
        let v = &self.ovol.volumes[self.entries[i].vol].1;
        let file = v.index.files().get(r.file as usize).map_or("?", |f| f.path.as_str());
        format!("{file} @ 0x{:x}, kind version {}", r.offset, r.kind_version)
    }
}
