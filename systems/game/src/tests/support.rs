//! Shared set-up for the game crate's tests: the menu layout, the installed roots, games and scripted runs.

use std::path::PathBuf;

use menu::Layout;

use crate::script::{Options, Run};
use crate::{Game, Session};

/// The menu layout's text, as the game ships it.
pub(crate) const LAYOUT: &str = include_str!("../../../../assets/menu/gt-menu-v2.json");

/// The four installed roots, GT2 first: the folders under `GTL_INSTALLED` (default `~/.cache/gt-legacy/ovol`).
pub(crate) fn roots() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let base = std::env::var_os("GTL_INSTALLED").map_or_else(|| home.join(".cache/gt-legacy/ovol"), PathBuf::from);
    ["gt2", "gt1", "gt3", "gt4"].iter().map(|t| base.join(t)).collect()
}

/// The menu layout, parsed.
pub(super) fn layout() -> Layout {
    Layout::from_json(LAYOUT).unwrap()
}

/// A game with nothing installed, at the title or (`skip_title`) past it.
pub(super) fn game(skip_title: bool) -> Game {
    let session = Session {
        roots: Vec::new(),
        titles: Vec::new(),
        skip_title,
        controls: Default::default(),
        ..Default::default()
    };
    Game::new(session, layout())
}

/// A log that drops every line.
pub(crate) fn quiet(_: &str) {}

/// [`game`] past the title, after `script` at a display rate of `hz`.
pub(super) fn run(script: &str, hz: u64) -> Run {
    let o = Options {
        display_hz: hz,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(game(true), None, &o, quiet);
    r.script(script).unwrap();
    r
}

/// The dealers script without installs (no dealers to find: its steps are logged, not errors).
pub(super) const DEALERS: &str =
    "connect 0\nmove 1140 300\nwait 0.1\nclick\nwait 0.6\nmove 700 500\nwait 0.1\nclick\nwait 0.1\npad down\n\
    pad down\nwheel -1\nwait 0.1\nscreen dealer nissan\npad a\nwait 0.3\npad start\nmove 1700 184\nclick\nrclick\n\
    wait 0.6\n";

/// The dump without its display line (the part a replay writes: the state and one hash per tick).
pub(super) fn state_part(r: &Run) -> String {
    r.dump()
        .lines()
        .filter(|l| !l.starts_with("display "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A free drive on the installed GT2: hold, throttle with steering, a gear up, the pad's triggers, a pause and
/// Quit race from the pause menu (up from Continue wraps to Quit race, which goes straight back to the menu).
pub(super) const FREE_DRIVE: &str =
    "drive - 59\nwait 0.2\nwait 4.5\ndrive-key throttle down\nwait 3\ndrive-key left down\nwait 1\ndrive-key left up\n\
    drive-key shift-up down\nwait 0.1\ndrive-key shift-up up\nwait 2\ndrive-key throttle up\nconnect 0\n\
    drive-key throttle down\ndrive-key right down\nwait 2\ndrive-key right up\ndrive-key throttle up\nwait 0.5\n\
    key escape\nwait 0.2\nkey up\nwait 0.1\nkey enter\nwait 0.5\nwait 0.3\n";

/// The installed GT2 root: `GT2_INSTALLED` (default `~/.cache/gt-legacy/ovol/gt2`).
pub(crate) fn installed_gt2() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    std::env::var_os("GT2_INSTALLED").map_or_else(|| home().join(".cache/gt-legacy/ovol/gt2"), PathBuf::from)
}

/// [`FREE_DRIVE`] at 60 Hz with the default controls, recorded in `dir` when one is given.
pub(super) fn drive_run(dir: Option<&std::path::Path>) -> Run {
    drive_run_with(dir, Default::default())
}

/// [`drive_run`] with the controls `controls`.
pub(super) fn drive_run_with(dir: Option<&std::path::Path>, controls: crate::pad::Controls) -> Run {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls,
        ..Default::default()
    };
    let o = Options {
        display_hz: 60,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    if let Some(d) = dir {
        r.recorder = Some(crate::record::Recorder::create(d, &r.game.session, LAYOUT, &[]).unwrap());
    }
    r.script(FREE_DRIVE).unwrap();
    r
}

/// A free drive with every input at whole sixths of a second (drive keys, the pause menu, Quit race, back to
/// the menu). No pad hold: the script releases a held pad one display frame after its time, a whole tick at 30 Hz.
pub(super) const DRIVE_SIXTHS: &str =
    "drive - 59\nwait 1\nwait 4.5\ndrive-key throttle down\nwait 3\ndrive-key left down\nwait 1\ndrive-key left up\n\
    drive-key shift-up down\nwait 0.5\ndrive-key shift-up up\nwait 2\ndrive-key throttle up\ndrive-key throttle down\n\
    drive-key right down\nwait 2\ndrive-key right up\ndrive-key throttle up\nwait 0.5\nkey escape\nwait 0.5\nkey up\n\
    wait 0.5\nkey enter\nwait 1\nwait 0.5\n";

/// [`DRIVE_SIXTHS`] at a display rate of `hz` with the default controls.
pub(super) fn drive_at(hz: u64) -> Run {
    drive_at_with(hz, Default::default())
}

/// [`drive_at`] with the controls `controls`.
pub(super) fn drive_at_with(hz: u64, controls: crate::pad::Controls) -> Run {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls,
        ..Default::default()
    };
    let o = Options {
        display_hz: hz,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    let mut r = Run::new(Game::new(session, layout()), None, &o, quiet);
    r.script(DRIVE_SIXTHS).unwrap();
    r
}

/// Pause, Restart, Settings (km/h), the physics switch (restarts on modern), Quit race.
pub(super) const PAUSE_RESTART: &str =
    "drive - 59\nwait 4.5\ndrive-key throttle down\nwait 2\ndrive-key throttle up\nkey escape\nwait 0.3\nkey down\n\
    wait 0.2\nkey enter\nwait 5\ndrive-key throttle down\nwait 1.5\nkey escape\nwait 0.3\nkey down\nwait 0.2\n\
    key down\nwait 0.2\nkey enter\nwait 0.2\nkey right\nwait 0.2\nkey escape\nwait 0.2\nkey down\nwait 0.2\n\
    key enter\nwait 5\ndrive-key throttle up\nwait 1\nkey escape\nwait 0.3\nkey up\nwait 0.2\nkey enter\nwait 0.5\n";

/// The controls with modern physics at the earlier port's defaults.
pub(super) fn modern_controls() -> crate::pad::Controls {
    crate::pad::Controls {
        physics: physics::PhysicsChoice::modern(),
        ..Default::default()
    }
}

/// A run at 30 Hz (one display frame a tick) on the installed GT2.
pub(super) fn run_at_30(controls: crate::pad::Controls) -> Run {
    let session = Session {
        roots: vec![installed_gt2()],
        titles: Vec::new(),
        skip_title: true,
        controls,
        ..Default::default()
    };
    let o = Options {
        display_hz: 30,
        size: (1920, 1080),
        out: std::env::temp_dir(),
    };
    Run::new(Game::new(session, layout()), None, &o, quiet)
}
