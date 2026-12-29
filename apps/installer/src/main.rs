//! The installer as a program of its own, for scripts and tests; it is not shipped. The game holds the same library
//! and starts itself with the word `install` (apps/game).

use std::process::ExitCode;

fn main() -> ExitCode {
    match installer::Program::this(&[]) {
        Ok(p) => installer::main(&std::env::args().skip(1).collect::<Vec<_>>(), &p),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
