//! Several players' cars at once (split screen). GT2's two-player battle (`80014ED0`)
//! gives each player's car its whole engine, heard from its own camera alone, centered, at full level, and no other
//! car into a player's half. So here: each player's car is made as the one player's car is and plays on voices of its
//! own. With three and four players, which GT2 has not, each is turned down ([`level`]).
//!
//! The mixer's voices: the first car's first ones, the menus' two, two for the start's beeps, the rest of the first
//! car's, then a block for each other car of the race, a player's or the field's.

use engine_audio::Command;

use crate::engine::{FIRST_VOICE, LAST_VOICE};
use crate::{field, menu};

/// The voices a car may use, from 0 (the made-up engine's) on.
const BLOCK: usize = LAST_VOICE + 1;
/// How many cars can be players'.
pub const CARS: usize = 4;
/// The voices of the start's beeps, left and right: past the menus'.
pub const START_VOICES: [usize; 2] = [menu::FIRST_VOICE + 2, menu::FIRST_VOICE + 3];
/// Where the first car's voices that would fall on the menus' and past them are.
const MORE: usize = START_VOICES[1] + 1;
/// The second car's first voice.
const OTHERS: usize = MORE + BLOCK - menu::FIRST_VOICE;
/// The first voice no car has.
const END: usize = OTHERS + (field::CARS - 1) * BLOCK;

const _: () = assert!(FIRST_VOICE == 1 && menu::FIRST_VOICE < BLOCK && CARS <= field::CARS && END <= engine_audio::VOICES);

/// Each car's level with `players` in the race: GT2's full level for one and two; past that the cars together are as
/// loud as two (their powers add up).
pub fn level(players: usize) -> f32 {
    (2.0 / players.max(2) as f32).sqrt()
}

/// The commands of player `k`'s car (from 0), made for the one player's voices, on his own and at `level`.
pub fn for_player(mut cs: Vec<Command>, k: usize, level: f32) -> Vec<Command> {
    onto(&mut cs, |v| voice(v, k));
    for c in &mut cs {
        if let Command::Start { left, right, .. } | Command::Set { left, right, .. } = c {
            *left *= level;
            *right *= level;
        }
    }
    cs
}

/// The commands moved to other voices.
pub(crate) fn onto(cs: &mut [Command], to: impl Fn(usize) -> usize) {
    for c in cs {
        match c {
            Command::Start { voice, .. }
            | Command::Set { voice, .. }
            | Command::Stop { voice }
            | Command::Release { voice, .. } => *voice = to(*voice),
            Command::StopAll | Command::Master(_) | Command::Reverb(_) | Command::Stream(_) => {}
        }
    }
}

/// The mixer's voice for a car's `voice`, car `k` of the race (from 0).
pub fn voice(voice: usize, k: usize) -> usize {
    match k.min(field::CARS - 1) {
        0 if voice < menu::FIRST_VOICE => voice,
        0 => MORE + voice - menu::FIRST_VOICE,
        k => OTHERS + (k - 1) * BLOCK + voice,
    }
}

/// The other way: a car's voice and the car of one of the mixer's (None: no car's).
pub fn of(at: usize) -> Option<(usize, usize)> {
    match at {
        v if v < menu::FIRST_VOICE => Some((v, 0)),
        v if (MORE..OTHERS).contains(&v) => Some((v - MORE + menu::FIRST_VOICE, 0)),
        v if (OTHERS..END).contains(&v) => Some(((v - OTHERS) % BLOCK, (v - OTHERS) / BLOCK + 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
