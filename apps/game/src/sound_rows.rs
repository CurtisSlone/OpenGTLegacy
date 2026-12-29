//! A snapshot's sound rows as the sound rules' inputs: which race is heard, each car of it ([`tick`]), and where the
//! game is for the music ([`scene`]). The window's sound and the headless WAV both read a snapshot through here.

use audio::field::{Ear, FieldCar};
use audio::music::Scene;
use audio::race::{Car, CarKey, FieldKey, Player, Shots, Tick};
use audio::songs::Title;
use game::heard::CarHeard;
use game::snapshot::{RaceShot, SoundShot};

/// The race whose cars are heard: only while it is driven (Results keeps the race for its page, with the last
/// tick's rpm and squeal in it), and only with a car in it.
pub(crate) fn heard(s: &game::Snapshot) -> Option<&RaceShot> {
    let driven = matches!(s.state, game::GameState::Race(_));
    s.race.as_ref().filter(|r| driven && r.sound.car)
}

/// Where the game is, for the music: a race from its start signal on, the menus, the results and the tools; nothing
/// while a race is loaded or waits for its start (paused or not), and nothing on the title screen. `shown`: the
/// race's picture is there.
pub(crate) fn scene(s: &game::Snapshot, shown: bool) -> Scene {
    let r = s.race.as_ref().map(|r| (r.key.draw.course_id.as_str(), r.to_go));
    scene_of(s.state, r, shown)
}

/// [`scene`] of a state and its race's course and steps to the start.
fn scene_of(state: game::GameState, race: Option<(&str, i32)>, shown: bool) -> Scene {
    use game::{GameState, LoadJob, RaceStep};
    match state {
        GameState::Race(RaceStep::Holding) => Scene::Quiet,
        GameState::Race(RaceStep::Paused) if race.is_some_and(|r| r.1 > 0) => Scene::Quiet,
        GameState::Race(step) if shown => {
            let id = race.map_or("", |r| r.0);
            Scene::Race { title: Title::of(id).unwrap_or_default(), paused: step == RaceStep::Paused }
        }
        GameState::Menu | GameState::Arcade | GameState::PreRace | GameState::Results | GameState::Screen(_) => {
            Scene::Menu
        }
        // (the menus' own short loads: the song goes on)
        GameState::Loading(LoadJob::Arcade | LoadJob::Catalog | LoadJob::UsedCars | LoadJob::PreRace) => Scene::Menu,
        _ => Scene::Quiet,
    }
}

/// A car's sound inputs for one tick, its last blow-off and hit in them (the sound rules play each once).
fn car_input(s: &SoundShot) -> audio::CarInput {
    // (a player's tires: GT2's x 3)
    let tire = |k: usize| {
        let l = s.loops[k];
        ((l.level * 3).min(0x4000) as f32 / 16384.0, f32::from(l.pitch) / 4096.0)
    };
    audio::CarInput {
        rpm: s.rpm as f32,
        load: f32::from(s.mix_load) / 128.0,
        throttle: f32::from(s.mix_throttle) / 128.0,
        paused: false,
        blow_off: Some(f32::from(s.blow_off.max(0)) / 4096.0),
        blow_load: s.blow_load,
        hit: Some(audio::Hit { car: s.hit.car, impact: f32::from(s.hit.impact) / 4096.0, push: s.hit.push }),
        squeal: f32::from(s.squeal) / 16384.0,
        slides: s.slides.map(|s| audio::Slide {
            on: s.on,
            side: s.side,
            along: s.along,
            ratio: s.ratio,
            surface: s.surface,
            down: s.down,
            rim: s.rim,
            hub: s.hub,
            load: s.load,
        }),
        rush: Some(audio::Rush { speed: s.speed, draft: s.draft, tire_width: s.tire_width }),
        whine: (f32::from(s.turbo) / 128.0, f32::from(s.boost) / 6144.0),
        kerb: tire(1),
        dirt: tire(2),
        inside: s.inside,
    }
}

/// How many one-shot sounds a car has had.
fn shots(s: &SoundShot) -> Shots {
    Shots { blow_offs: s.blow_offs, hits: s.hit.count }
}

/// Player `k`'s car's sound inputs in race `r` (from 0; None: no such player).
fn player_sound(r: &RaceShot, k: usize) -> Option<&SoundShot> {
    match k.checked_sub(1) {
        None => Some(&r.sound),
        Some(k) => r.others.get(k).map(|o| &o.sound),
    }
}

/// What the sound loads for player `k`'s car in race `r` (None: no such player, or the car has no content ID).
fn player_key(r: &RaceShot, k: usize) -> Option<CarKey> {
    let d = &r.key.draw;
    player_sound(r, k)?;
    let Some(k) = k.checked_sub(1) else {
        return d.car_id.clone().map(|id| (id, d.car_root.clone(), d.sound_variant));
    };
    let own = d.field.get(k).filter(|f| !f.id.is_empty())?;
    Some((own.id.clone(), own.root.clone(), own.sound_variant))
}

/// Player `k`'s car in race `r` (from 0; None: no such player).
fn player(r: &RaceShot, k: usize) -> Option<Player> {
    let s = player_sound(r, k)?;
    Some(Player { key: player_key(r, k), shots: shots(s), input: car_input(s) })
}

/// What car `k` of race `r` loads as one of the field (None: nothing to load a sound by).
fn field_key(r: &RaceShot, k: usize, c: &CarHeard) -> Option<FieldKey> {
    if c.player {
        return player_key(r, k).map(|c| (c, false));
    }
    let f = r.key.draw.field.get(k.checked_sub(1)?).filter(|f| !f.id.is_empty())?;
    Some(((f.id.clone(), f.root.clone(), f.sound_variant), f.turbo))
}

/// Car `k` of race `r` as the views hear it.
fn car(r: &RaceShot, k: usize, c: &CarHeard) -> Car {
    let heard = FieldCar {
        engine: car_input(&c.sound),
        player: c.player,
        loops: c.sound.loops.map(|l| (l.level as f32 / 16384.0, f32::from(l.pitch) / 4096.0)),
        place: c.place,
        velocity: c.velocity,
    };
    Car { key: field_key(r, k, c), ghost: c.ghost, shots: shots(&c.sound), car: heard }
}

/// What a tick's snapshot says of race `r`, for the sound rules.
pub(crate) fn tick(r: &RaceShot) -> Tick {
    Tick {
        players: std::array::from_fn(|k| player(r, k)),
        cars: r.heard.cars.iter().enumerate().map(|(k, c)| car(r, k, c)).collect(),
        ears: r.heard.ears.iter().map(|e| Ear { place: e.place, right: e.right, velocity: e.velocity }).collect(),
        paused: r.hud.paused,
        to_go: r.to_go,
        cues: game::snapshot::START_CUES,
        root: r.key.draw.car_root.clone(),
    }
}

#[cfg(test)]
mod tests;
