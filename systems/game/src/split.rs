//! Split screen: a race with two to four local players. The request names player 1's
//! car as any race does and the other players' after it ([`DriveRequest::others`]); the players' cars are the world's
//! first ones, in the players' order, and GT2's AI drives the rest of the grid.
//!
//! The race itself is Arcade's road race (GT2's kind 4) for any number of players: GT2's own two-player battle (kind
//! 0) knows two cars only. What is kept of the battle is its camera and
//! its sound rule. (Its slow car boost, [`Rules::catch_up`], runs in recordings from before it was taken out alone.)

use ovol::io::Ovol;
use race::field::Pick;
use profile_classic::load::{EntryCar, RaceBuild};
use profile_classic::resources::DriverKind;

use crate::pad::players::PLAYERS;
use crate::race::{CarCx, DriveRequest, Entrant, FieldCar, Level, Rivals, build_car};

/// The cars a race can have (GT2's).
pub const CARS: usize = 6;

/// What a split screen race is raced with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub laps: u8,
    /// How many AI cars were asked for; at most [`rivals`] fit beside the players.
    pub rivals: u8,
    /// The rivals' event.
    pub level: Level,
    /// GT2's slow car boost between the players (0 off, 1 or 2): an old recording's. A new race reads it and leaves it out
    /// ([`crate::pad::Controls::rubber_band`]).
    pub catch_up: u8,
    pub seed: u32,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { laps: 2, rivals: CARS as u8 - 2, level: Level::Normal, catch_up: 0, seed: 0 }
    }
}

impl Rules {
    /// The request's words: `split LAPS RIVALS LEVEL CATCH-UP SEED`.
    pub fn words(self) -> String {
        let level = self.level.name().to_ascii_lowercase();
        format!(" split {} {} {level} {} {}", self.laps, self.rivals, self.catch_up, self.seed)
    }

    /// The words after `split`; those left out are the default's.
    pub fn parse(w: &[&str]) -> Result<Rules, String> {
        let d = Rules::default();
        let num = |k: usize, d: u32, lo: u32, hi: u32| match w.get(k) {
            None => Ok(d),
            Some(t) => match t.parse::<u32>() {
                Ok(n) if (lo..=hi).contains(&n) => Ok(n),
                _ => Err(format!("drive: split: {t:?}: {lo} to {hi}")),
            },
        };
        let level = match w.get(2).copied() {
            None | Some("normal") => Level::Normal,
            Some("easy") => Level::Easy,
            Some("difficult") => Level::Difficult,
            Some(l) => return Err(format!("drive: split: level {l:?}: easy, normal or difficult")),
        };
        if w.len() > 5 {
            return Err(format!("drive: split {}: LAPS RIVALS LEVEL CATCH-UP SEED", w.join(" ")));
        }
        Ok(Rules {
            laps: num(0, d.laps.into(), 1, 99)? as u8,
            rivals: num(1, d.rivals.into(), 0, CARS as u32 - 2)? as u8,
            level,
            catch_up: num(3, d.catch_up.into(), 0, 2)? as u8,
            seed: num(4, d.seed, 0, u32::MAX)?,
        })
    }
}

/// How many rivals race beside `players` players when `asked` were asked for.
pub fn rivals(asked: u8, players: usize) -> usize {
    usize::from(asked).min(CARS.saturating_sub(players))
}

/// The grid place (0: the front) of player `p` (from 0) behind `rivals` rivals: the players start at the back, as in
/// a Single Race, player 1 the first of them.
fn grid(p: usize, rivals: usize) -> u8 {
    (rivals + p) as u8
}

/// The field of a split screen race, built around player 1's car (the free drive `b`).
pub(crate) struct Field {
    pub b: RaceBuild,
    /// The cars from the second on.
    pub entrants: Vec<Entrant>,
    /// What the drawing and the sound load for the other players' cars, by car.
    pub drawn: Vec<(usize, FieldCar)>,
}

/// Builds the field. `laps`: the course's (one on a point-to-point course).
#[allow(clippy::too_many_arguments)]
pub(crate) fn field(
    cx: &CarCx,
    req: &DriveRequest,
    d: &ovol::models::records::gt2_classic::LicenceDemo,
    mut b: RaceBuild,
    rules: Rules,
    laps: u8,
    notes: &mut Vec<String>,
    draw: impl FnOnce(&mut RaceBuild, &[Pick], &mut Vec<String>) -> Result<Rivals, String>,
) -> Result<Field, String> {
    let players = req.others.len() + 1;
    if !(2..=PLAYERS).contains(&players) {
        return Err(format!("split screen is for 2 to {PLAYERS} players, not {players}"));
    }
    let rivals = rivals(rules.rivals, players);
    let class = cx.data.player_class(&b.entries[0]);
    let player = b.entries.swap_remove(0);
    let (mut b, mut picks) = cx
        .data
        .arcade_race(player, cx.stem, rules.level, class, laps, rules.seed, cx.options)
        .map_err(|e| e.0)?;
    b.entries.truncate(1 + rivals);
    picks.truncate(rivals);
    for (k, e) in b.entries.iter_mut().skip(1).enumerate() {
        e.grid = Some((rivals - 1 - k) as u8);
    }
    b.entries[0].grid = Some(grid(0, rivals));
    b.start.catch_up = rules.catch_up;
    // the rivals' cars, before the other players take their places in front of them in the list
    let (listed, mixed) = if rivals > 0 { draw(&mut b, &picks, notes)? } else { Default::default() };
    let rivals = b.entries.len() - 1;
    b.entries[0].grid = Some(grid(0, rivals));
    let mut drawn: Vec<_> = mixed.into_iter().map(|(k, c)| (k + players - 1, c)).collect();
    let mut entrants = Vec::new();
    for (p, r) in req.others.iter().enumerate().map(|(k, r)| (k + 1, r)) {
        let built = build_car(cx, r, d, true, p, notes).map_err(|e| format!("player {}: {e}", p + 1))?;
        let entry = built.b.entries.into_iter().next().ok_or("no race entry")?;
        b.entries.insert(p, EntryCar { grid: Some(grid(p, rivals)), driver: DriverKind::player(p), ..entry });
        // a racing modification's body is another car's model
        let body = r.garage.as_ref().filter(|g| g.body != g.car).and_then(|g| crate::race_draw::car_id(g.body));
        let id = body.or(built.car_id);
        let variant = match (&id, r.paint) {
            (Some(id), Some(_)) => {
                let o = Ovol::shared(&built.car_root).map_err(|e| e.to_string())?;
                menu::paint::variant(&o, id, r.paint)
            }
            _ => 0,
        };
        drawn.push((
            p,
            FieldCar {
                id: id.clone().unwrap_or_default(),
                variant,
                root: built.car_root,
                seat: built.seat,
                wheel: built.wheel,
                sound_variant: built.sound_variant,
                turbo: false,
            },
        ));
        entrants.push(Entrant { car: built.car, id, color: 0, variant });
    }
    entrants.extend(listed);
    notes.push(format!(
        "{}: split screen, {players} players, {rivals} rivals ({}, event {}), {laps} lap(s){}, seed {}",
        cx.stem,
        rules.level.name(),
        b.event_id,
        if rules.catch_up > 0 { format!(", catch-up {}", rules.catch_up) } else { String::new() },
        rules.seed
    ));
    Ok(Field { b, entrants, drawn })
}

#[cfg(test)]
mod tests;
