//! Split screen's lobby: Arcade Mode's page for a race of two to four players. Whoever
//! opens it is Player 1; a button on another controller (or Enter on the keyboard) joins as the next player. Each
//! player picks a car with the Arcade's own picker and says ready; Player 1 also has the course, the rules and START.
//!
//! The lobby owns what the players chose ([`Lobby`]); which device is whose is in the session's
//! [`Controls`], as everywhere: joining gives the device to the player ([`sit`]), and leaving the lobby puts every
//! player's back as the Options page has them.

use input::Dir;
use input::prompt::{CIRCLE, CROSS, SQUARE, START, TRIANGLE};
use input::{MenuAction, Source};
use menu::arcade::Chip;
use menu::lobby::{LobbyShot, LobbySpot as Spot, SeatShot};

use crate::arcade::{Arcade, Mode, Outcome, PickKind};
use crate::pad::Controls;
use crate::pad::players::{DeviceSet, PLAYERS, Player, player_name};
use crate::prerace::Origin;
use crate::race::{DriveRequest, Level, RaceMode};
use crate::split::{CARS, Rules, rivals};
use crate::{Game, GameEvent, GameState, LoadJob};

/// The chips: the physics, the laps, how many rivals, their level (and the catch-up in a recording from before it was taken
/// out).
const CHIPS: usize = 4;
const LAPS: usize = 1;

/// What one player chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seat {
    /// The car (an index into the Arcade's list), and the garage car when it is one.
    pub car: Option<usize>,
    pub owned: Option<usize>,
    pub ready: bool,
}

/// The lobby while it is open.
#[derive(Clone)]
pub struct Lobby {
    /// The players in the lobby, Player 1 first.
    pub seats: Vec<Seat>,
    /// Where Player 1 is on the page.
    pub spot: Spot,
    pub rules: Rules,
    /// The catch-up chip is there (a recording from before it was taken out).
    pub catch_up: bool,
    /// Whose picker is open.
    pub choosing: Option<usize>,
    /// The card under it: the mode, course and car it goes back to.
    card: (Mode, Option<usize>, Option<usize>, Option<usize>),
    /// The players' devices before the lobby gave them out.
    players: [Player; PLAYERS],
}

impl std::fmt::Debug for Lobby {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Lobby { seats, spot, rules, choosing, .. } = self;
        write!(f, "Lobby {{ {seats:?}, {spot:?}, {rules:?}, choosing: {choosing:?} }}")
    }
}

impl Lobby {
    /// The rivals that race beside the players here.
    fn rivals(&self) -> usize {
        rivals(self.rules.rivals, self.seats.len())
    }

    /// Who keeps the race from starting, and why.
    fn waits(&self) -> Result<(), String> {
        if self.seats.len() < 2 {
            return Err(format!("Split Screen needs a second player: {CROSS} on another controller joins."));
        }
        for (p, s) in self.seats.iter().enumerate() {
            if s.car.is_none() {
                return Err(format!("{} has no car yet.", player_name(p)));
            }
            if !s.ready {
                return Err(format!("{} is not ready yet.", player_name(p)));
            }
        }
        Ok(())
    }

    fn chips(&self) -> usize {
        CHIPS + usize::from(self.catch_up)
    }

    fn step(&mut self, d: Dir) {
        let chips = self.chips();
        self.spot = match (self.spot, d) {
            (Spot::Course, Dir::Down) => Spot::Car,
            (Spot::Car, Dir::Up) => Spot::Course,
            (Spot::Car, Dir::Down) => Spot::Chip(0),
            (Spot::Chip(_), Dir::Up) => Spot::Car,
            (Spot::Chip(_), Dir::Down) => Spot::Start,
            (Spot::Chip(k), Dir::Left) => Spot::Chip(k.saturating_sub(1)),
            (Spot::Chip(k), Dir::Right) if k + 1 < chips => Spot::Chip(k + 1),
            (Spot::Chip(_), Dir::Right) => Spot::Start,
            (Spot::Start, Dir::Left | Dir::Up) => Spot::Chip(chips - 1),
            (s, _) => s,
        };
    }
}

/// Gives the device of `src` to the next player after the `seated` ones. A player who had it in Options comes to the
/// seat with it, so his own button rows do too. `None`: no seat is free, or the source is no player's.
fn sit(c: &mut Controls, seated: usize, src: Source) -> Option<usize> {
    let d = match src {
        Source::Pad(s) => DeviceSet::pad(s),
        Source::Keyboard => DeviceSet::KEYBOARD,
        Source::Mouse => return None,
    };
    if seated >= PLAYERS {
        return None;
    }
    let has = |p: &Player| p.devices == d || (d == DeviceSet::KEYBOARD && p.on_keyboard());
    if let Some(p) = (seated..PLAYERS).find(|&p| has(&c.players[p])) {
        c.players.swap(seated, p);
    }
    c.players[seated].devices = d;
    for p in &mut c.players[seated + 1..] {
        if has(p) || p.devices == DeviceSet::ANY {
            p.devices = DeviceSet::NONE;
        }
    }
    Some(seated)
}

/// Whose the device of `src` is, of the `seated` players.
fn who(c: &Controls, seated: usize, src: Source) -> Option<usize> {
    c.players[..seated].iter().position(|p| match src {
        Source::Pad(s) => p.devices == DeviceSet::pad(s),
        Source::Keyboard => p.devices == DeviceSet::KEYBOARD,
        Source::Mouse => false,
    })
}

fn device_name(d: DeviceSet) -> String {
    match d.slot() {
        Some(s) => format!("Controller {}", s + 1),
        None if d == DeviceSet::KEYBOARD => "Keyboard".into(),
        None => String::new(),
    }
}

impl Arcade {
    /// Opens the lobby with one player; `players`: the devices as they were before it.
    fn open_lobby(&mut self, before: Mode, course: Option<usize>, players: [Player; PLAYERS], catch_up: bool) {
        let mut rules = self.split.unwrap_or_default();
        rules.seed = self.seed;
        self.lobby = Some(Lobby {
            seats: vec![Seat { car: self.car, owned: self.owned, ready: false }],
            spot: Spot::Car,
            rules,
            catch_up,
            choosing: None,
            card: (before, course, self.car, self.owned),
            players,
        });
    }

    /// The card again, as it was; returns the players' devices from before the lobby. The rules are kept for the next
    /// time.
    fn shut_lobby(&mut self) -> Option<[Player; PLAYERS]> {
        let l = self.lobby.take()?;
        self.split = Some(l.rules);
        self.picker = None;
        self.grid = false;
        let (mode, course, car, owned) = l.card;
        self.mode = mode;
        if !self.course.is_some_and(|k| self.lists_course(k)) {
            self.course = course;
        }
        (self.car, self.owned) = (car, owned);
        self.spot = menu::arcade::Spot::Mode(3);
        Some(l.players)
    }

    /// Player `p` opens a picker on what is chosen now.
    fn lobby_pick(&mut self, p: usize, kind: PickKind) {
        let Some(l) = self.lobby.as_mut() else { return };
        let Some(s) = l.seats.get_mut(p) else { return };
        if kind == PickKind::Car {
            s.ready = false;
            (self.car, self.owned) = (s.car, s.owned);
        }
        l.choosing = Some(p);
        self.open(kind);
    }

    /// The picker closed: its player has what is on it.
    fn lobby_picked(&mut self, kind: PickKind) {
        let Some(l) = self.lobby.as_mut() else { return };
        let p = l.choosing.take().unwrap_or(0);
        if let Some(s) = l.seats.get_mut(p).filter(|_| kind == PickKind::Car) {
            (s.car, s.owned) = (self.car, self.owned);
        }
    }

    /// An action of player `p` in the lobby.
    fn lobby_apply(&mut self, p: usize, a: MenuAction, now: f64) -> Outcome {
        self.note = None;
        if let Some(k) = self.picker.as_ref().map(|x| x.kind) {
            // the picker is one player's at a time (Player 1 may close it: a controller can go while it is open)
            let own = self.lobby.as_ref().is_some_and(|l| l.choosing == Some(p));
            if own || (p == 0 && a == MenuAction::Back) {
                let before = self.shown_car_id();
                let _ = self.picker_apply(a);
                if self.picker.is_none() {
                    self.lobby_picked(k);
                } else if self.shown_car_id() != before {
                    self.since = now;
                }
            }
            return Outcome::Stay;
        }
        let Some(l) = self.lobby.as_mut() else { return Outcome::Stay };
        let Some(seat) = l.seats.get_mut(p) else { return Outcome::Stay };
        match a {
            MenuAction::ButtonY => {
                if seat.car.is_none() {
                    self.note = Some(format!("{}: choose a car first ({CROSS}).", player_name(p)));
                } else {
                    seat.ready = !seat.ready;
                }
            }
            MenuAction::Start => return self.lobby_start(p),
            MenuAction::Select if p > 0 => self.lobby_pick(p, PickKind::Car),
            MenuAction::Move(d) if p == 0 => l.step(d),
            MenuAction::ButtonX if p == 0 && l.spot == Spot::Chip(LAPS) => {
                l.rules.laps = if l.rules.laps <= 1 { 99 } else { l.rules.laps - 1 };
            }
            MenuAction::Select => match l.spot {
                Spot::Course => self.lobby_pick(0, PickKind::Course),
                Spot::Car => self.lobby_pick(0, PickKind::Car),
                Spot::Chip(0) => return Outcome::SwitchPhysics,
                Spot::Chip(k) => {
                    let most = (CARS - l.seats.len().min(CARS)) as u8;
                    let r = &mut l.rules;
                    match k {
                        LAPS => r.laps = r.laps % 99 + 1,
                        2 => r.rivals = (r.rivals.min(most) + 1) % (most + 1),
                        3 => {
                            r.level = match r.level {
                                Level::Easy => Level::Normal,
                                Level::Normal => Level::Difficult,
                                Level::Difficult => Level::Easy,
                            }
                        }
                        _ => r.catch_up = (r.catch_up + 1) % 3,
                    }
                }
                Spot::Start => return self.lobby_start(0),
            },
            _ => {}
        }
        Outcome::Stay
    }

    /// Player `p` wants to start: that says he is ready; the race starts when everyone is.
    fn lobby_start(&mut self, p: usize) -> Outcome {
        let no_course = self.course_pick().is_none();
        let Some(l) = self.lobby.as_mut() else { return Outcome::Stay };
        if let Some(s) = l.seats.get_mut(p).filter(|s| s.car.is_some()) {
            s.ready = true;
        }
        if let Err(e) = l.waits() {
            self.note = Some(e);
            return Outcome::Stay;
        }
        if no_course {
            self.note = Some("Choose a course first.".into());
            return Outcome::Stay;
        }
        Outcome::Split
    }

    /// The lobby as the page draws it; `c`: whose each device is.
    fn lobby_shot(&self, l: &Lobby, c: &Controls) -> LobbyShot {
        let seats = (0..PLAYERS)
            .map(|p| {
                let Some(s) = l.seats.get(p) else {
                    return SeatShot { player: p, ..SeatShot::default() };
                };
                let pick = s.car.and_then(|k| self.cars.get(k));
                SeatShot {
                    player: p,
                    joined: true,
                    device: device_name(c.players[p].devices),
                    keys: c.players[p].devices == DeviceSet::KEYBOARD,
                    car: pick.map(|x| self.car_item(&self.owned_pick(x, s.owned), s.owned.is_some())),
                    ready: s.ready,
                }
            })
            .collect();
        let r = &l.rules;
        let chip = |label: &str, value: String, on: bool| Chip { label: label.into(), value, on };
        let one_run = self.one_run();
        let mut chips = vec![
            chip("Physics", self.physics.into(), true),
            chip("Laps", if one_run { "1".into() } else { r.laps.to_string() }, !one_run),
            chip("Rivals", l.rivals().to_string(), true),
            chip("Level", r.level.name().into(), l.rivals() > 0),
        ];
        if l.catch_up {
            chips.push(chip("Catch-up", ["Off", "Mild", "Strong"][usize::from(r.catch_up.min(2))].into(), true));
        }
        LobbyShot {
            seats,
            course: self.course_pick().map(|c| self.course_item(c)),
            chips,
            spot: l.spot,
            ready: l.waits().is_ok() && self.course_pick().is_some(),
        }
    }

    /// The page with the lobby on it (nothing else of the card shows).
    pub fn shot_with(&self, c: &Controls) -> menu::arcade::Shot {
        let mut s = self.shot();
        let Some(l) = &self.lobby else { return s };
        if let (Some(p), Some(k)) = (s.picker.as_mut(), l.choosing) {
            let what = if p.cars { "Choose a Car" } else { "Choose a Course" };
            p.title = format!("{}: {what}", player_name(k));
            for h in s.hints.iter_mut().filter(|h| h.0 == CIRCLE) {
                h.1 = "Back to the lobby".into();
            }
            return s;
        }
        s.title = "Split Screen".into();
        s.info = Some(format!("{} of {PLAYERS} players", l.seats.len()));
        s.car = None;
        s.lobby = Some(self.lobby_shot(l, c));
        let own = match l.spot {
            Spot::Course => "Course",
            Spot::Car => "Car",
            Spot::Chip(_) => "Change",
            Spot::Start => "Start the race",
        };
        s.hints = [(CROSS, own), (TRIANGLE, "Ready"), (START, "Race"), (CIRCLE, "Leave")]
            .map(|(k, w)| (k.to_string(), w.to_string()))
            .to_vec();
        if l.spot == Spot::Chip(LAPS) {
            s.hints.insert(1, (SQUARE.into(), "One lap less".into()));
        }
        s
    }
}

impl Game {
    /// An action in Arcade Mode while the lobby is open, or the one that opens it. False: it is the card's own.
    pub(crate) fn lobby_action(&mut self, a: MenuAction, src: Source, now: f64) -> bool {
        let Some(x) = self.arcade.as_mut() else { return false };
        let Some(l) = &x.lobby else {
            return false;
        };
        let c = &mut self.session.controls;
        let seated = l.seats.len();
        let Some(p) = who(c, seated, src) else {
            if matches!(a, MenuAction::Select | MenuAction::Start) && x.picker.is_none() {
                self.join(src);
            }
            return true;
        };
        if a == MenuAction::Back && x.picker.is_none() {
            let ready = l.seats[p].ready;
            match (ready, p) {
                (true, _) => {
                    if let Some(s) = x.lobby.as_mut().and_then(|l| l.seats.get_mut(p)) {
                        s.ready = false;
                    }
                }
                (false, 0) => self.close_lobby(),
                (false, _) => {
                    // those after him move up, each with his own device and buttons
                    c.players[p..seated].rotate_left(1);
                    if let Some(l) = x.lobby.as_mut() {
                        l.seats.remove(p);
                    }
                    self.events.push(GameEvent::Said(format!("lobby: {} left", player_name(p))));
                }
            }
            return true;
        }
        let out = x.lobby_apply(p, a, now);
        let page = out == Outcome::Split && self.session.controls.pre_race;
        let was = self.arcade.as_ref().map(|x| (x.seed, None));
        self.arcade_outcome(out);
        if let Some((seed, last)) = was.filter(|_| page) {
            let x = self.arcade.as_ref();
            let owned = x.and_then(|x| x.lobby.as_ref()).map(|l| l.seats.iter().map(|s| s.owned).collect()).unwrap_or_default();
            let rally = x.and_then(|x| x.course_pick()).is_some_and(|c| c.rally);
            self.page_before(Origin::Arcade { seed, last }, owned, rally);
        }
        true
    }

    /// The Split Screen tile was chosen from device `src`: the lobby with its player in it.
    pub(crate) fn open_lobby(&mut self, before: Mode, course: Option<usize>, src: Source) {
        let players = self.session.controls.players;
        let band = self.session.controls.rubber_band;
        let Some(x) = self.arcade.as_mut() else { return };
        x.open_lobby(before, course, players, band);
        // (the mouse has no seat: its player is on the keyboard)
        let src = if src == Source::Mouse { Source::Keyboard } else { src };
        sit(&mut self.session.controls, 0, src);
    }

    /// The device of `src` joins as the next player.
    fn join(&mut self, src: Source) {
        let Some(l) = self.arcade.as_mut().and_then(|x| x.lobby.as_mut()) else { return };
        if let Some(p) = sit(&mut self.session.controls, l.seats.len(), src) {
            l.seats.push(Seat::default());
            let d = device_name(self.session.controls.players[p].devices);
            self.events.push(GameEvent::Said(format!("lobby: {} joined on {d}", player_name(p))));
        }
    }

    /// The lobby is left: the card and the players' devices as they were.
    pub(crate) fn close_lobby(&mut self) {
        if let Some(players) = self.arcade.as_mut().and_then(Arcade::shut_lobby) {
            self.session.controls.players = players;
        }
    }

    /// Everyone is ready: the race.
    pub(crate) fn split_drive(&mut self) {
        let Some(x) = self.arcade.as_mut() else { return };
        let (Some(course), Some(l)) = (x.course_pick().cloned(), x.lobby.as_mut()) else { return };
        for s in &mut l.seats {
            s.ready = false;
        }
        let (seats, rules) = (l.seats.clone(), l.rules);
        x.seed = race::field::next_seed(x.seed);
        if let Some(l) = x.lobby.as_mut() {
            l.rules.seed = x.seed;
        }
        let ids: Vec<Option<String>> =
            seats.iter().map(|s| s.car.and_then(|k| x.cars.get(k)).map(|c| c.id.clone())).collect();
        let mut each = Vec::new();
        for (s, car) in seats.iter().zip(ids) {
            let (garage, own_setup, parts) = self.owned_garage(s.owned, course.rally);
            let paint = self.owned_color(s.owned);
            each.push(DriveRequest { car, garage, own_setup, parts, paint, ..DriveRequest::default() });
        }
        let others = each.split_off(1);
        let Some(first) = each.pop() else { return };
        // (a garage car's mileage grows by what Player 1 drives: the garage is his)
        self.driving = seats[0].owned;
        self.running = None;
        self.request = Some(DriveRequest { course: Some(course.id), mode: RaceMode::Split(rules), others, ..first });
        self.next = Some(GameState::Loading(LoadJob::Race));
    }

    /// A script's step in the lobby: `car P ID`, `laps N`, `rivals N`, `level WORD`, `ready P`, `go` (and an old
    /// recording's `catch-up N`).
    pub(crate) fn lobby_script(&mut self, step: &str) -> Result<(), String> {
        let w: Vec<&str> = step.split_whitespace().collect();
        let Some(x) = self.arcade.as_mut() else { return Err("lobby: Arcade Mode is not open".into()) };
        let Some(l) = x.lobby.as_mut() else { return Err("lobby: not open (arcade mode split)".into()) };
        let seat = |t: &str| {
            t.parse::<usize>().ok().and_then(|p| p.checked_sub(1)).ok_or_else(|| format!("lobby: {step:?}: no player {t}"))
        };
        match w[..] {
            ["car", p, id] => {
                let k = x.cars.iter().position(|c| c.id == id).ok_or_else(|| format!("lobby: no car {id:?}"))?;
                let s = l.seats.get_mut(seat(p)?).ok_or_else(|| format!("lobby: {step:?}: nobody joined there"))?;
                *s = Seat { car: Some(k), ..Seat::default() };
            }
            ["ready", p] => {
                l.seats.get_mut(seat(p)?).ok_or_else(|| format!("lobby: {step:?}: nobody joined there"))?.ready = true;
            }
            ["laps" | "rivals" | "level" | "catch-up", v] if w[0] != "catch-up" || l.catch_up => {
                let r = l.rules;
                let (laps, rivals, level, up) =
                    (r.laps.to_string(), r.rivals.to_string(), r.level.name().to_lowercase(), r.catch_up.to_string());
                let pick = |name: &str, old: &str| if w[0] == name { v.to_string() } else { old.to_string() };
                let all = [
                    pick("laps", &laps),
                    pick("rivals", &rivals),
                    pick("level", &level),
                    pick("catch-up", &up),
                    r.seed.to_string(),
                ];
                l.rules = Rules::parse(&all.each_ref().map(String::as_str))?;
            }
            ["go"] => match x.lobby_start(0) {
                Outcome::Split => self.split_drive(),
                _ => return Err(format!("lobby: go: {}", x.note.clone().unwrap_or_default())),
            },
            _ => {
                return Err(format!(
                    "lobby: {step:?}: car P ID, laps N, rivals N, level WORD, ready P or go"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
