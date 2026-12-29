//! The strip that tells the song which has just begun: its name, artist and game, and how long it has
//! played of how long. A plain one, for [`SECONDS`], clear of the rest: in the menus under the side menu, in a race at the
//! bottom of the picture between the map and the tachometer, in split screen at the bottom of the views.

use audio::music::Now;
use audio::songs::Song;
use menu::draw::page::Page;
use menu::layout::Align;

use crate::front::Res;
use crate::music::length;
use crate::snapshot::Snapshot;
use crate::state::{GameState, RaceStep};

/// How long it shows, seconds.
const SECONDS: f64 = 5.0;

/// When which song began, by the pictures' clock.
#[derive(Debug, Default)]
pub struct Strip {
    /// The last song's number, and when it was first seen.
    begun: Option<(u32, f64)>,
}

impl Strip {
    /// The song to tell at `t`, when `now` plays.
    pub fn at(&mut self, now: Option<Now>, t: f64) -> Option<Now> {
        let now = now?;
        let since = match self.begun {
            Some((n, since)) if n == now.begun && since <= t => since,
            _ => t,
        };
        self.begun = Some((now.begun, since));
        Some(now).filter(|_| t - since < SECONDS)
    }
}

/// Where it goes, design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Lines under each other in this box.
    Box([f32; 4]),
    /// One line round `x`, at most `w` wide, from `y` on and `h` tall.
    Line { x: f32, y: f32, w: f32, h: f32 },
}

/// Its place in the picture of `g` (None: not told there). `race`: the race's picture is there.
pub fn place(g: &Snapshot, race: bool) -> Option<Place> {
    match g.state {
        // (the left column's end: no page draws there)
        GameState::Menu | GameState::Arcade | GameState::PreRace => Some(Place::Box([16.0, 912.0, 368.0, 152.0])),
        // (left of the table)
        GameState::Results => Some(Place::Box([16.0, 912.0, 316.0, 152.0])),
        GameState::Race(step) if race => {
            let players = g.race.as_ref().map_or(1, |r| r.others.len() + 1);
            Some(line(players, step == RaceStep::Paused))
        }
        _ => None,
    }
}

fn line(players: usize, paused: bool) -> Place {
    match players {
        // (over the pause menu's own line at the bottom)
        _ if paused => Place::Line { x: 960.0, y: 950.0, w: 1000.0, h: 44.0 },
        1 => Place::Line { x: 960.0, y: 1010.0, w: 1000.0, h: 50.0 },
        // (the quarter nobody drives in, under the standings)
        3 => Place::Line { x: 1440.0, y: 1036.0, w: 900.0, h: 36.0 },
        _ => Place::Line { x: 960.0, y: 1040.0, w: 900.0, h: 36.0 },
    }
}

/// `0:12 / 3:45`, or only the first (a file that does not say how long it is).
fn time(now: Now, song: &Song) -> String {
    if song.seconds > 0.0 {
        format!("{} / {}", length(now.played.min(song.seconds)), length(song.seconds.round()))
    } else {
        length(now.played)
    }
}

const PAD: f32 = 16.0;
const GAP: f32 = 28.0;

pub fn draw(p: &mut Page<'_>, place: Place, song: &Song, now: Now) -> Res<()> {
    let black = p.color("gt2-black", [0, 0, 0]);
    let (game, time) = (now.id.title.name(), time(now, song));
    match place {
        Place::Box([x, y, w, h]) => {
            p.rect([x, y, w, h], black, None, false, Some(0.7))?;
            let (left, right, inner) = (x + PAD, x + w - PAD, w - 2.0 * PAD);
            let lines = if song.artist.is_empty() { [42.0, 0.0, 84.0, 124.0] } else { [30.0, 67.0, 108.0, 142.0] };
            let name = p.fit("sub-ink", &song.name, inner)?;
            p.text("sub-ink", &name, [left, y + lines[0]], Align::Left)?;
            if !song.artist.is_empty() {
                let artist = p.fit("sub", &song.artist, inner)?;
                p.text("sub", &artist, [left, y + lines[1]], Align::Left)?;
            }
            p.text("small-label", game, [left, y + lines[2]], Align::Left)?;
            p.text("small-label", &time, [right, y + lines[3]], Align::Right)
        }
        Place::Line { x, y, w, h } => {
            // the game and the time whole, the name and the artist in what is left
            let ends = p.width("small-label", game)? + p.width("small-label", &time)? + 2.0 * PAD + 3.0 * GAP;
            let room = w - ends;
            // (the artist may have what a short name leaves)
            let left = room - p.width("sub-ink", &song.name)?;
            let artist = p.fit("sub", &song.artist, left.max(room * 0.42))?;
            let aw = p.width("sub", &artist)?;
            let name = p.fit("sub-ink", &song.name, room - aw)?;
            let parts = [("sub-ink", name.as_str()), ("sub", &artist), ("small-label", game), ("small-label", &time)];
            let parts = parts.into_iter().filter(|s| !s.1.is_empty());
            let parts: Vec<(&str, &str, f32)> =
                parts.map(|(st, s)| Ok((st, s, p.width(st, s)?))).collect::<Res<_>>()?;
            let all = parts.iter().map(|s| s.2 + GAP).sum::<f32>() - GAP + 2.0 * PAD;
            let mut at = x - all * 0.5;
            p.rect([at, y, all, h], black, None, false, Some(0.6))?;
            at += PAD;
            for (st, s, sw) in parts {
                let base = p.mid_line(st, y, h)?;
                p.text(st, s, [at, base], Align::Left)?;
                at += sw + GAP;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
