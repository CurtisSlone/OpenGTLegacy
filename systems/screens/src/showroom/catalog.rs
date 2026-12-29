//! The installed cars (the `catalog` crate's, G5) and the Showroom's library lines made from them.

pub use catalog::cars::*;

use content_library::{Item, Root};

/// The opened roots as the catalog reads them.
pub fn roots(roots: &[Root]) -> Vec<catalog::Root<'_>> {
    roots
        .iter()
        .map(|r| catalog::Root {
            path: &r.path,
            ovol: &r.ovol,
        })
        .collect()
}

/// Every installed car of `roots` (the catalog's read on the opened roots).
pub fn read(roots: &[Root]) -> Installed {
    Installed::read_with_editions(&self::roots(roots))
}

/// The library's items, in the cars' order.
pub fn items(inst: &Installed) -> Vec<Item> {
    inst.cars
        .iter()
        .map(|e| Item {
            id: e.id.clone(),
            title: e.title.clone(),
            group: e
                .description
                .maker
                .as_deref()
                .map(|m| inst.maker_name(m))
                .unwrap_or_default(),
            label: Installed::car_label(e),
            detail: inst.detail(e),
            marked: e.not_in_game,
        })
        .collect()
}
