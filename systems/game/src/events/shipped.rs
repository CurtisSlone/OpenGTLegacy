//! The leagues and their events as the game ships them: the `League`, `EventPlan` and `EventWords` records of the
//! `game` volume (`ovol::io::game`), read once at the first use. The folder is the one `ovol::io::game::dir` gives.
//! A volume that is missing or does not read is logged, and the game then has no leagues' events.

use std::sync::OnceLock;

use ovol::models::records::league::Program;

static SHIPPED: OnceLock<Program> = OnceLock::new();

/// The shipped records.
pub fn program() -> &'static Program {
    SHIPPED.get_or_init(|| {
        read().unwrap_or_else(|e| {
            crate::race::log(&format!("events: the leagues and their events: {e}"));
            Program::default()
        })
    })
}

/// Takes `p` as the shipped records, for a program that has them from elsewhere than the volume next to it (a test
/// that builds them from the repository's `assets/`). False: they were read already, and `p` is not used.
pub fn set(p: Program) -> bool {
    SHIPPED.set(p).is_ok()
}

#[cfg(not(test))]
fn read() -> std::io::Result<Program> {
    ovol::io::game::program(&ovol::io::game::dir())
}

/// In this crate's tests: built from the repository's `assets/`.
#[cfg(test)]
fn read() -> std::io::Result<Program> {
    assets::repository_program()
}
