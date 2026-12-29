//! The four local players: what each drives with ([`Player`]), the keyboard's keys as
//! drive keys ([`KeyMap`], [`KeyDesk`]), which controller is whose ([`Controls::claim`], [`Desk`]), and the inputs a race
//! takes every tick, one per player ([`PlayerInputs`]).
//!
//! A race for one reads player 1's; a split screen race ([`crate::split`]) one for each of its players.

use engine_controller::{DeviceId, PadSnapshot};
use engine_controller::keys::Key;
use physics::DriverInput;

use super::{Controls, PadSetup};
use crate::InputItem;
use crate::music::Skip;
use crate::race::DriveKey;
use crate::rumble::Vibration;

/// How many can play on one machine.
pub const PLAYERS: usize = 4;

/// Which controller a player's set takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadPick {
    /// The first one nobody else has chosen (player 1, until the player chooses one).
    First,
    /// The controller in this XInput slot (0 to 3).
    Slot(u8),
}

/// What a player drives with: a set of the controller contract's devices, for now a controller and the keyboard.
/// `game.cfg` names the sets it always has (`none`, `any`, `keyboard`, `pad1` to `pad4`); the set prints as the one
/// device it was before the sets (`Pad(0)`, `Any`), so the state dumps keep their text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceSet {
    pub pad: Option<PadPick>,
    pub keyboard: bool,
}

impl std::fmt::Debug for DeviceSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.pad, self.keyboard) {
            (None, false) => write!(f, "None"),
            (None, true) => write!(f, "Keyboard"),
            (Some(PadPick::First), true) => write!(f, "Any"),
            (Some(PadPick::First), false) => write!(f, "First"),
            (Some(PadPick::Slot(s)), false) => write!(f, "Pad({s})"),
            (Some(PadPick::Slot(s)), true) => write!(f, "Pad({s})+Keyboard"),
        }
    }
}

impl DeviceSet {
    /// Nothing: not playing (players 2 to 4).
    pub const NONE: DeviceSet = DeviceSet { pad: None, keyboard: false };
    /// The first controller nobody else has, and the keyboard beside it (player 1, until the player chooses one).
    pub const ANY: DeviceSet = DeviceSet { pad: Some(PadPick::First), keyboard: true };
    pub const KEYBOARD: DeviceSet = DeviceSet { pad: None, keyboard: true };

    /// The controller in slot `s` (0 to 3).
    pub const fn pad(s: u8) -> DeviceSet {
        DeviceSet { pad: Some(PadPick::Slot(s)), keyboard: false }
    }

    /// From its word; player `p` (from 0) decides between none and any.
    pub fn parse(s: &str, p: usize) -> Result<DeviceSet, String> {
        Ok(match s {
            "any" if p == 0 => DeviceSet::ANY,
            "none" if p > 0 => DeviceSet::NONE,
            "keyboard" => DeviceSet::KEYBOARD,
            "pad1" => DeviceSet::pad(0),
            "pad2" => DeviceSet::pad(1),
            "pad3" => DeviceSet::pad(2),
            "pad4" => DeviceSet::pad(3),
            _ => return Err(format!("{s:?}: {}, keyboard, pad1, pad2, pad3 or pad4", if p == 0 { "any" } else { "none" })),
        })
    }

    /// Its word in `game.cfg` (a set no word names yet: its devices joined by `+`).
    pub fn word(self) -> String {
        let pad = match self.pad {
            None => None,
            Some(PadPick::First) if self.keyboard => return "any".into(),
            Some(PadPick::First) => Some("first".to_string()),
            Some(PadPick::Slot(s)) => Some(format!("pad{}", (s & 3) + 1)),
        };
        let v: Vec<String> = pad.into_iter().chain(self.keyboard.then(|| "keyboard".to_string())).collect();
        if v.is_empty() { "none".into() } else { v.join("+") }
    }

    /// What player `p` has when nothing is chosen.
    fn rest(p: usize) -> DeviceSet {
        if p == 0 { DeviceSet::ANY } else { DeviceSet::NONE }
    }

    /// The controller's slot, when the set names one.
    pub fn slot(self) -> Option<u8> {
        match self.pad {
            Some(PadPick::Slot(s)) => Some(s),
            _ => None,
        }
    }

    /// The first controller nobody has, whichever it is ("any").
    pub fn is_any(self) -> bool {
        self.pad == Some(PadPick::First)
    }

    pub fn is_empty(self) -> bool {
        self == DeviceSet::NONE
    }

    /// Whether the set names device `d` (a controller taken on "any" is not named).
    pub fn has(self, d: DeviceId) -> bool {
        match d {
            DeviceId::Pad(s) => self.slot() == Some(s),
            DeviceId::Keyboard => self.keyboard,
        }
    }

    /// The devices the set names.
    pub fn named(self) -> impl Iterator<Item = DeviceId> {
        self.slot().map(DeviceId::Pad).into_iter().chain(self.keyboard.then_some(DeviceId::Keyboard))
    }
}

/// The keys of each driving control ([`DriveKey::ALL`]'s order), at most two each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeyMap([[Option<Key>; 2]; DriveKey::ALL.len()]);

impl std::fmt::Debug for KeyMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyMap({})", self.text())
    }
}

/// The keys as they come, the same for whoever has the keyboard.
const KEYS: [[Option<Key>; 2]; DriveKey::ALL.len()] = {
    use Key::*;
    // throttle, brake, left, right, shift up, shift down, handbrake, reverse, race display, view, look back
    [
        [Some(ArrowUp), Some(KeyW)],
        [Some(ArrowDown), Some(KeyS)],
        [Some(ArrowLeft), Some(KeyA)],
        [Some(ArrowRight), Some(KeyD)],
        [Some(KeyE), None],
        [Some(KeyQ), None],
        [Some(Space), None],
        [Some(KeyR), None],
        [Some(KeyH), None],
        [Some(KeyV), None],
        [Some(KeyC), None],
    ]
};

impl Default for KeyMap {
    fn default() -> Self {
        KeyMap(KEYS)
    }
}

impl KeyMap {
    /// The keys of `d`.
    pub fn keys(&self, d: DriveKey) -> impl Iterator<Item = Key> + '_ {
        self.0[d as usize].iter().flatten().copied()
    }

    /// The control `k` works.
    pub fn drive(&self, k: Key) -> Option<DriveKey> {
        DriveKey::ALL.into_iter().find(|d| self.0[*d as usize].contains(&Some(k)))
    }

    /// The keys of `d` for the player ("Up or W").
    pub fn name(&self, d: DriveKey) -> String {
        let v: Vec<&str> = self.keys(d).map(Key::name).collect();
        if v.is_empty() { "Not set".into() } else { v.join(" or ") }
    }

    fn take(&mut self, k: Key) {
        for c in &mut self.0 {
            if c[0] == Some(k) {
                *c = [c[1], None];
            } else if c[1] == Some(k) {
                c[1] = None;
            }
        }
    }

    /// `throttle=ArrowUp+KeyW,brake=...` (a control without a key: `none`).
    pub fn text(&self) -> String {
        let of = |d: DriveKey| {
            let v: Vec<&str> = self.keys(d).map(Key::id).collect();
            format!("{}={}", d.name(), if v.is_empty() { "none".into() } else { v.join("+") })
        };
        DriveKey::ALL.map(of).join(",")
    }

    /// Takes a [`KeyMap::text`]; the controls it does not name keep their keys, but for those it gives to others.
    pub fn set(&mut self, text: &str) -> Result<(), String> {
        let mut named: Vec<(DriveKey, Vec<Key>)> = Vec::new();
        for kv in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (d, keys) = kv.split_once('=').ok_or_else(|| format!("{kv:?}: CONTROL=KEY"))?;
            let d = DriveKey::parse(d.trim()).ok_or_else(|| format!("{kv:?}: no such control"))?;
            let key = |w: &str| Key::parse(w).ok_or_else(|| format!("{kv:?}: no key {w:?}, or one the menus keep"));
            let own: Vec<Key> =
                keys.split('+').map(str::trim).filter(|k| *k != "none").map(key).collect::<Result<_, _>>()?;
            if own.len() > 2 {
                return Err(format!("{kv:?}: at most two keys"));
            }
            if let Some(k) = own.iter().enumerate().find(|(i, k)| own[..*i].contains(k) || named.iter().any(|n| n.1.contains(k))) {
                return Err(format!("{} is there twice", k.1.id()));
            }
            named.push((d, own));
        }
        for k in named.iter().flat_map(|n| &n.1) {
            self.take(*k);
        }
        for (d, own) in named {
            self.0[d as usize] = [own.first().copied(), own.get(1).copied()];
        }
        Ok(())
    }
}

/// Which gearbox a player's car has (`transmission = automatic | manual`): GT2's transmission byte, 0 automatic, 1 manual.
/// Automatic still shifts with the shift buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transmission {
    #[default]
    Automatic,
    Manual,
}

impl Transmission {
    pub fn parse(s: &str) -> Result<Transmission, String> {
        match s {
            "automatic" => Ok(Transmission::Automatic),
            "manual" => Ok(Transmission::Manual),
            _ => Err(format!("{s:?}: automatic or manual")),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Transmission::Automatic => "automatic",
            Transmission::Manual => "manual",
        }
    }

    /// GT2's byte.
    pub fn byte(self) -> u8 {
        u8::from(self == Transmission::Manual)
    }
}

/// One local player: the device and its assignments. Both the controller's and the keyboard's are kept whichever is in
/// use.
#[derive(Clone, Copy, PartialEq)]
pub struct Player {
    pub devices: DeviceSet,
    pub keys: KeyMap,
    pub pad: PadSetup,
    /// The gearbox of the cars this player drives.
    pub transmission: Transmission,
    /// How strong the controller vibrates.
    pub vibration: Vibration,
}

impl std::fmt::Debug for Player {
    /// As the derived form; the transmission only when manual and the vibration only when it is not Medium (the state dumps
    /// from before them keep their text).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Player");
        d.field("device", &self.devices).field("keys", &self.keys).field("pad", &self.pad);
        if self.transmission != Transmission::Automatic {
            d.field("transmission", &self.transmission);
        }
        if self.vibration != Vibration::Medium {
            d.field("vibration", &self.vibration);
        }
        d.finish()
    }
}

impl Player {
    /// Player `p` (from 0) as it comes.
    pub fn of(p: usize) -> Player {
        Player {
            devices: DeviceSet::rest(p),
            keys: KeyMap::default(),
            pad: PadSetup::default(),
            transmission: Transmission::Automatic,
            vibration: Vibration::Medium,
        }
    }

    pub fn on_keyboard(&self) -> bool {
        self.devices.keyboard
    }

    pub fn on_pad(&self) -> bool {
        self.devices.pad.is_some()
    }
}

/// "Player 2".
pub fn player_name(p: usize) -> String {
    format!("Player {}", p + 1)
}

/// A driving control's name.
pub fn drive_name(d: DriveKey) -> &'static str {
    match d {
        DriveKey::Throttle => "Throttle",
        DriveKey::Brake => "Brake",
        DriveKey::Left => "Steer left",
        DriveKey::Right => "Steer right",
        DriveKey::ShiftUp => "Shift up",
        DriveKey::ShiftDown => "Shift down",
        DriveKey::Handbrake => "Handbrake",
        DriveKey::Reverse => "Reverse",
        DriveKey::Hud => "Race display",
        DriveKey::View => "Change view",
        DriveKey::LookBack => "Look back",
    }
}

impl Controls {
    /// Any of players 2 to 4 has a device.
    pub fn others(&self) -> bool {
        self.players[1..].iter().any(|p| !p.devices.is_empty())
    }

    /// Who has chosen the controller in `slot`.
    pub fn owner(&self, slot: usize) -> Option<usize> {
        self.players.iter().position(|p| p.devices.slot().is_some_and(|s| usize::from(s) == slot))
    }

    /// The slot player `p` drives with, of those `there`: the chosen one, or for "any" the first nobody has chosen.
    pub fn slot_of(&self, p: usize, there: [bool; 4]) -> Option<usize> {
        match self.players[p].devices.pad {
            Some(PadPick::Slot(s)) => Some(usize::from(s)).filter(|s| there.get(*s) == Some(&true)),
            Some(PadPick::First) => (0..4).find(|&s| there[s] && self.owner(s).is_none()),
            None => None,
        }
    }

    /// Who has the keyboard: one player at a time.
    pub fn keyboard(&self) -> Option<usize> {
        self.players.iter().position(Player::on_keyboard)
    }

    /// A controller for player `p`, of those `there`: one nobody plays with.
    fn free_slot(&self, p: usize, there: [bool; 4]) -> Option<usize> {
        (0..4).find(|&s| there[s] && (0..PLAYERS).all(|o| o == p || (self.slot_of(o, there) != Some(s) && self.owner(s) != Some(o))))
    }

    /// Player `p` chose a controller, without saying which: one that nobody plays with, else the place of one that is
    /// still to come ([`Desk`] gives the player the next that does). Player 1 always has something to play with: it
    /// does not wait for one.
    pub fn choose_pad(&mut self, p: usize, there: [bool; 4]) -> Result<Option<String>, String> {
        if let Some(s) = self.free_slot(p, there) {
            return self.claim(p, DeviceSet::pad(s as u8), there);
        }
        if p == 0 {
            return Err("No controller is free. Connect one first.".into());
        }
        let s = (0..4).find(|&s| !there[s] && self.owner(s).is_none_or(|o| o == p)).ok_or("No controller is free.")?;
        self.players[p].devices = DeviceSet::pad(s as u8);
        Ok(Some(format!("Connect a controller for {}", player_name(p))))
    }

    /// Gives player `p` the set `d` of one device (or none), which is one player's at a time: who had it goes to a
    /// controller nobody plays with (the one `p` had, for another controller), else has nothing. Player 1 is never left
    /// so: it gets the keyboard instead, or the change is refused (the error says why, and nothing changed). Returns
    /// who lost what, for a note.
    pub fn claim(&mut self, p: usize, d: DeviceSet, there: [bool; 4]) -> Result<Option<String>, String> {
        let was = self.players;
        let loser = match d.slot() {
            Some(s) => self.owner(usize::from(s)).filter(|o| *o != p),
            None if d == DeviceSet::KEYBOARD => {
                self.players.iter().enumerate().position(|(i, o)| i != p && o.on_keyboard())
            }
            None => None,
        };
        self.players[p].devices = d;
        let Some(o) = loser else { return Ok(None) };
        // (on "any" the controller it drives with stays its own)
        let own = if was[o].devices.is_any() { (0..4).find(|&s| there[s] && self.owner(s).is_none()) } else { None };
        let swap = match (was[p].devices.slot(), d.slot()) {
            (Some(x), Some(_)) => Some(usize::from(x)).filter(|x| o != 0 || there[*x]),
            _ => None,
        };
        self.players[o].devices = DeviceSet::NONE;
        let pad = own.or(swap).or_else(|| self.free_slot(o, there));
        let what = if d == DeviceSet::KEYBOARD { "the keyboard".to_string() } else { "that controller".into() };
        self.players[o].devices = match pad {
            Some(s) => DeviceSet::pad(s as u8),
            None if o != 0 => DeviceSet::NONE,
            None if self.keyboard().is_none() => DeviceSet::KEYBOARD,
            None => {
                self.players = was;
                return Err(format!("{} needs {what}: no other is free for it", player_name(o)));
            }
        };
        let now = self.players[o].devices;
        Ok(Some(match now.slot() {
            Some(s) => format!("{} lost {what} and has controller {} now", player_name(o), s + 1),
            None if now == DeviceSet::KEYBOARD => format!("{} lost {what} and has the keyboard now", player_name(o)),
            None => format!("{} lost {what} and has no device now", player_name(o)),
        }))
    }

    /// Sets key `k` for `d` of player `p`: its only key from then on. The player's other control that had it keeps its
    /// second key, or gets the one `d` had. Returns what else changed.
    pub fn bind_key(&mut self, p: usize, d: DriveKey, k: Key) -> Option<String> {
        let map = &mut self.players[p].keys;
        let had = map.keys(d).find(|x| *x != k);
        map.0[d as usize] = [None; 2];
        let said = map.drive(k).map(|x| {
            map.take(k);
            if map.keys(x).next().is_none() {
                map.0[x as usize][0] = had;
            }
            format!("{} was {}, which is on {} now", k.name(), drive_name(x), map.name(x))
        });
        map.0[d as usize] = [Some(k), None];
        said
    }

    /// Put right what a hand-written `game.cfg` can say that this page cannot: a controller or the keyboard chosen
    /// twice, a look back on a button given away before there was one. Returns what changed.
    pub fn tidy(&mut self) -> Vec<String> {
        let mut said = Vec::new();
        for p in 0..PLAYERS {
            let d = self.players[p].devices;
            // (each device the set names, and is another's)
            let twice: Vec<DeviceId> = d
                .named()
                .filter(|x| match x {
                    DeviceId::Pad(s) => self.owner(usize::from(*s)) != Some(p),
                    DeviceId::Keyboard => self.keyboard() != Some(p),
                })
                .collect();
            let Some(first) = twice.first() else { continue };
            let what = match first {
                DeviceId::Pad(s) => format!("controller {}", s + 1),
                DeviceId::Keyboard => "the keyboard".into(),
            };
            self.players[p].devices = DeviceSet::NONE;
            said.push(format!("{what} is another player's: {} has no device", player_name(p)));
        }
        self.players.iter_mut().for_each(|p| p.pad.tidy());
        said
    }

    /// Player `p`'s buttons, keys and sticks as they come.
    pub fn reset_player(&mut self, p: usize) {
        let d = Player::of(p);
        let own = &mut self.players[p];
        own.pad.setup = d.pad.setup;
        own.pad.triggers = d.pad.triggers;
        own.pad.shape = d.pad.shape;
        own.keys = d.keys;
        if p == 0 {
            self.setup_source = super::SetupSource::Gt2;
        }
    }
}

// ---- the keyboard ----

/// What the window needs to know to turn a key into input (in each snapshot).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyWants {
    /// Whose the keyboard is (0 to 3), and that player's keys (None: nobody's).
    pub player: u8,
    pub keys: Option<KeyMap>,
    /// The Options page waits for a key: the next one goes to it as it is.
    pub wants_key: bool,
    /// A name is being typed: what the keys write goes to it ([`InputItem::Typed`]), not to the menus.
    pub text: bool,
}

impl KeyWants {
    pub fn of(c: &Controls, wants_key: bool) -> KeyWants {
        let p = c.keyboard();
        KeyWants { player: p.unwrap_or(0) as u8, keys: p.map(|p| c.players[p].keys), wants_key, text: false }
    }
}

/// The keys for the next song and the one before, in the menus and in a race ([`input::prompt::NEXT_SONG`]).
const SKIP_KEYS: [(Key, Skip); 2] = [(Key::Period, Skip::Next), (Key::Comma, Skip::Previous)];

/// The keyboard's keys as they are held, turned into the game's input (the window has one, and the script's runs).
#[derive(Clone, Debug, Default)]
pub struct KeyDesk {
    /// The keys down, and what each of them pressed.
    held: Vec<(Key, Option<(u8, DriveKey)>)>,
}

impl KeyDesk {
    /// Key `k` went down or up. What went down with it comes up with it, whatever the keys are set to by then; a
    /// control held by two keys comes up with the last.
    pub fn key(&mut self, w: &KeyWants, k: Key, down: bool) -> Vec<InputItem> {
        let item = |(p, d): (u8, DriveKey), down: bool| match p {
            0 => InputItem::Key(d, down),
            p => InputItem::PlayerKey(p, d, down),
        };
        if down {
            if w.wants_key {
                return vec![InputItem::KeyPressed(k)];
            }
            let on = w.keys.and_then(|m| m.drive(k)).map(|d| (w.player, d));
            self.held.retain(|h| h.0 != k);
            self.held.push((k, on));
            return on.into_iter().map(|x| item(x, true)).collect();
        }
        let Some(i) = self.held.iter().position(|h| h.0 == k) else { return Vec::new() };
        let on = self.held.remove(i).1;
        let still = self.held.iter().any(|h| h.1 == on);
        on.into_iter().filter(|_| !still).map(|x| item(x, false)).collect()
    }

    /// A key of the keyboard by winit's name went down (`repeat`: the system's own key repeat) or up: the input it
    /// is, in order: what it drives, then what it does in the menus, which no setting changes.
    pub fn event(&mut self, w: &KeyWants, id: &str, down: bool, repeat: bool) -> Vec<InputItem> {
        let mut v = match Key::parse(id) {
            Some(k) if !repeat => self.key(w, k, down),
            _ => Vec::new(),
        };
        // (the key the Options page waited for does nothing else)
        if !down || v.iter().any(|i| matches!(i, InputItem::KeyPressed(_))) {
            return v;
        }
        // (a key the player drives with is that; no key skips while a name is typed)
        let drives = |k| w.keys.is_some_and(|m| m.drive(k).is_some());
        if let Some((_, skip)) = SKIP_KEYS.iter().find(|s| Some(s.0) == Key::parse(id) && !drives(s.0)) {
            if !repeat && !w.text {
                v.push(InputItem::Music(*skip));
            }
            return v;
        }
        if let Some(a) = input::menu_key(id).map(input::key_action) {
            // held arrows repeat; the other keys act once a press
            if !repeat || matches!(a, input::MenuAction::Move(_)) {
                v.push(InputItem::Action(a, input::Source::Keyboard));
            }
        }
        v
    }

    /// The keys are no longer heard (a tool screen takes the keyboard).
    pub fn clear(&mut self) {
        self.held.clear();
    }
}

// ---- the controllers ----

/// A controller that comes back is looked for this long after the start: all that are there are seen by then.
const START_SECONDS: f64 = 1.5;

/// Whose controller comes back (game state: it goes by the recorded input).
///
/// XInput names a controller by its slot alone, so "the same controller" is the same slot. One that comes back in
/// another slot goes to the player who waits for one, when nobody has chosen that slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Desk {
    /// The slots that filled and were not looked at yet (in the first moments all of them are kept).
    fresh: [bool; 4],
}

impl Desk {
    /// The slots that filled in this tick (`came`), `there` after it: the player who gets a controller in a new slot,
    /// and the slot.
    pub fn changed(&mut self, c: &mut Controls, came: &[usize], there: [bool; 4], now: f64) -> Vec<(usize, usize)> {
        for s in came {
            self.fresh[*s] = true;
        }
        let mut given = Vec::new();
        if now < START_SECONDS || !self.fresh.contains(&true) {
            return given;
        }
        for p in 0..PLAYERS {
            let Some(want) = c.players[p].devices.slot() else { continue };
            if there[usize::from(want)] {
                continue;
            }
            // (player 1 on "any" has the first of the free ones)
            let first = c.slot_of(0, there).filter(|_| c.players[0].devices == DeviceSet::ANY);
            let free = (0..4).find(|&s| there[s] && self.fresh[s] && c.owner(s).is_none() && first != Some(s));
            if let Some(s) = free {
                c.players[p].devices = DeviceSet::pad(s as u8);
                given.push((p, s));
            }
        }
        self.fresh = [false; 4];
        given
    }
}

// ---- what a race takes ----

/// One player's input for a tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerInput {
    /// The player has a device.
    pub playing: bool,
    /// The device is there (a controller chosen and unplugged: false. The keyboard always is).
    pub connected: bool,
    /// The controls for the physics and the camera, through the player's own set-up.
    pub drive: DriverInput,
}

/// The tick's inputs, player 1 first.
pub type PlayerInputs = [PlayerInput; PLAYERS];

/// What a player's device says at a tick, before the player's set-up is applied.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Raw {
    pub pad: Option<PadSnapshot>,
    /// The drive keys held ([`DriveKey::bit`]).
    pub keys: u16,
    pub playing: bool,
    pub connected: bool,
}

/// The players' devices at a tick: `pads` the slots' newest states, `keys` each player's held drive keys.
pub fn raw(c: &Controls, pads: &[Option<PadSnapshot>; 4], keys: &[u16; PLAYERS]) -> [Raw; PLAYERS] {
    let there = pads.map(|p| p.is_some());
    std::array::from_fn(|p| {
        let pl = &c.players[p];
        let pad = c.slot_of(p, there).and_then(|s| pads[s]);
        Raw {
            pad,
            keys: if pl.on_keyboard() { keys[p] } else { 0 },
            playing: !pl.devices.is_empty(),
            connected: pl.on_keyboard() || pad.is_some(),
        }
    })
}

#[cfg(test)]
mod tests;
