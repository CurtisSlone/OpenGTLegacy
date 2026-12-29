//! The kinds of file the game writes through the writer thread ([`engine_storage::writer`]): the writer counts
//! and times writes by kind, and drops lines of the bounded kinds (the log and its console copy) when it is far
//! behind.

use engine_storage::writer::Kind;

/// `game.log`.
pub const LOG: Kind = Kind::bounded(0);
/// The log's copy on stderr (a console on Windows).
pub const CONSOLE: Kind = Kind::bounded(1);
/// The session's recording (`.rec`).
pub const RECORDING: Kind = Kind::new(2);
/// `game.cfg` (a setting changed).
pub const CFG: Kind = Kind::new(3);
/// Anything else (a screenshot, the pipeline cache, a save, a tool's file).
pub const OTHER: Kind = Kind::new(4);

/// Every kind with its name in the frame timing lines.
pub const KINDS: [(Kind, &str); 5] = [
    (LOG, "log"),
    (CONSOLE, "console"),
    (RECORDING, "rec"),
    (CFG, "cfg"),
    (OTHER, "other"),
];
