//! The installed courses (the `catalog` crate's, G5) and CourseRunner's library lines made from them.

pub use catalog::courses::*;

use content_library::{Item, Root};

/// Every course of `roots` (the catalog's read on the opened roots).
pub fn courses(roots: &[Root]) -> (Vec<Entry>, Vec<String>) {
    catalog::courses::courses(&crate::showroom::catalog::roots(roots))
}

/// The library's line: the title from the volume, the layout as the group, the content ID beside the name (when the
/// name is not the ID already).
pub fn item(e: &Entry) -> Item {
    let label = e.name();
    Item {
        id: e.line.id.clone(),
        title: e.volume.dir().to_string(),
        group: e.line.layout.map(layout_name).unwrap_or_default().to_string(),
        detail: if label == e.line.id {
            String::new()
        } else {
            e.line.id.clone()
        },
        label,
        marked: false,
    }
}
