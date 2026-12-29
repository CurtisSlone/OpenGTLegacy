//! GT2's random numbers, the classic way (RNG-CLASSIC).
//!
//! GT2 has one generator and **no global random state**: resident `task_random` steps a seed its caller owns,
//! `s' = 17 s + 17 (mod 2^32)`, and returns `s' ^ rotl16(s')`. Every draw site seeds its own stream from time
//! (the VBlank total) at the moment it runs, except the race music (a session stream: VBlank total + the boot
//! seed, drawn once per race start) and the trackside boards (a seed kept in the race set-up, so a replay
//! rebuilds the same boards). Nothing draws inside a race frame.
//!
//! This module is the typed side: [`ClassicRng`] (the exact generator), the seeds ([`session_seed`],
//! [`boot_seed`]) and one function per purpose, each consuming draws in GT2's exact order:
//!
//! | Stream | Function | Draws |
//! |---|---|---|
//! | music | [`race_music`] | 1 per race start: tune = d % 6 |
//! | boards | [`place_boards`] | per set: a shuffle of its slots, then one 12-bit draw per item while slots remain |
//! | result page | [`result_page_spin`] | 4: angle = d1 & 0xFFF, d2 and d3 unused, swing = (d4 & 0x7F) + 80 |
//! | prize car | [`prize_car`] | 1: d % prize count |
//! | opponents | [`pick_opponent`] | re-roll until usable, a 29-in-32 re-roll on a repeat (64 at most), the color |
//! | colors | [`replacement_color`], [`prize_colors`] | 1 per car: d % the car's color count |
//! | course | [`random_course`] | 1: d % the list's length |
//! | free-race field | [`free_field_car`] | re-roll until usable, then the color |
//! | arcade link | [`arcade_link_words`] | 2 (Arcade disc menus only) |
//!
//! No addresses, offsets or GT2 memory layout here: the game's data comes in through typed values or the
//! [`FieldSource`] trait, whose methods are asked in the game's order. Every draw site and branch marks itself
//! ([`mark`], a no-op that names the place; the [`MARKS`] table lists each one).

// ---------------------------------------------------------------------------------------------------------
// The generator

/// GT2's generator on a seed it owns (resident `task_random`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassicRng {
    seed: u32,
}

engine_storage::keep!(ClassicRng { seed });

/// Anything that hands out GT2 draws in order: [`ClassicRng`] itself, or the adapter (which makes the game's
/// `task_random` call for each draw).
pub trait DrawSource {
    /// The next draw (32 bits; its two halves are always equal).
    fn draw(&mut self) -> u32;
}

impl ClassicRng {
    pub const fn new(seed: u32) -> Self {
        ClassicRng { seed }
    }
    /// The seed as it is now (after the last draw): what GT2 leaves in the caller's seed word.
    pub const fn seed(&self) -> u32 {
        self.seed
    }
    /// One step: `s' = 17 s + 17`, returns `s' ^ rotl16(s')`.
    #[inline]
    pub fn next_draw(&mut self) -> u32 {
        self.seed = step(self.seed);
        output(self.seed)
    }
}

impl DrawSource for ClassicRng {
    #[inline]
    fn draw(&mut self) -> u32 {
        self.next_draw()
    }
}

/// The seed step: `17 s + 17` modulo 2^32.
#[inline]
pub const fn step(s: u32) -> u32 {
    s.wrapping_mul(17).wrapping_add(17)
}

/// The step backward (17 is odd, so the step is a bijection): `(s - 17) * 17^-1`.
#[inline]
pub const fn unstep(s: u32) -> u32 {
    s.wrapping_sub(17).wrapping_mul(INV17)
}

/// 17^-1 modulo 2^32.
pub const INV17: u32 = 0xF0F0_F0F1;

/// The output of a stepped seed: `s ^ rotl16(s)` (both halves equal `hi ^ lo`).
#[inline]
pub const fn output(s: u32) -> u32 {
    s ^ s.rotate_left(16)
}

/// `a % b` as GT2's unsigned remainders run on the R3000A: `b == 0` gives `a`.
#[inline]
pub const fn rem_u(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { a % b }
}

/// The race session's music seed (race task constructor): the VBlank total at construction plus the boot seed.
#[inline]
pub const fn session_seed(vblank_total: u32, boot_seed: u32) -> u32 {
    vblank_total.wrapping_add(boot_seed)
}

/// The boot seed from the root counters read once at boot: `c0 ^ c1 << 4 ^ c2 << 8 ^ c3 << 12` (each a 16-bit
/// read; `c3` is the fourth counter slot, which the PS1 does not have: whatever the bus returns there).
#[inline]
pub const fn boot_seed(c: [u16; 4]) -> u32 {
    (c[0] as u32) ^ ((c[1] as u32) << 4) ^ ((c[2] as u32) << 8) ^ ((c[3] as u32) << 12)
}

// ---------------------------------------------------------------------------------------------------------
// Branch marks (CHARTER section 7)

/// Every draw site and branch of this module. `fixture`: a recording reached it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mark {
    Draw,
    MusicDraw,
    JingleLicence,
    JingleKind7,
    JingleNone,
    JingleRollingCount,
    JingleSpecial,
    JingleCourseMatch,
    JingleOther,
    JingleHoldRaised,
    JingleReplayMuted,
    BoardsSkipped,
    BoardsShuffleRedraw,
    BoardItemPlaced,
    BoardItemRejected,
    BoardItemBlocked,
    BoardLeftover,
    ResultPageSpin,
    PrizeCar,
    OpponentNoEntries,
    OpponentUnusable,
    OpponentRepeatRedraw,
    OpponentRepeatKept,
    OpponentRepeatOutOfTries,
    OpponentFixedColor,
    OpponentRandomColor,
    OpponentDullColorRedraw,
    ReplacementFixedColor,
    ReplacementRandomColor,
    CoursePick,
    CourseEmptyList,
    PrizeColor,
    FreeFieldUnusable,
    FreeFieldCar,
    ArcadeLink,
}

/// (mark, name) in [`Mark`] order.
pub const MARKS: &[(Mark, &str)] = &[
    (Mark::Draw, "task_random: a draw"),
    (Mark::MusicDraw, "race start: music draw (tune = d % 6)"),
    (Mark::JingleLicence, "race start: jingle 2 (kind 3, licence)"),
    (Mark::JingleKind7, "race start: jingle 1 (kind 7)"),
    (Mark::JingleNone, "race start: no jingle (no race hold)"),
    (
        Mark::JingleRollingCount,
        "race start: jingle 4, tune 11 (set-up +0x580)",
    ),
    (
        Mark::JingleSpecial,
        "race start: jingle tune 10 (GT Mode, the special course)",
    ),
    (
        Mark::JingleCourseMatch,
        "race start: the course name compared (GT Mode)",
    ),
    (Mark::JingleOther, "race start: jingle tune 12"),
    (
        Mark::JingleHoldRaised,
        "race start: race hold raised to the jingle length",
    ),
    (Mark::JingleReplayMuted, "race start: replay, jingle muted"),
    (
        Mark::BoardsSkipped,
        "boards: none (flag, no name, or the course not in the board file)",
    ),
    (Mark::BoardsShuffleRedraw, "boards: shuffle hit a filled slot (redraw)"),
    (Mark::BoardItemPlaced, "boards: item placed (r <= chance)"),
    (Mark::BoardItemRejected, "boards: item left out (r > chance)"),
    (
        Mark::BoardItemBlocked,
        "boards: item kind 19 (never placed, still a draw)",
    ),
    (Mark::BoardLeftover, "boards: leftover slots onto the set's first board"),
    (Mark::ResultPageSpin, "result page: the object's four draws"),
    (Mark::PrizeCar, "prize car: d % prize count (win / championship)"),
    (Mark::OpponentNoEntries, "opponents: the event lists no cars"),
    (Mark::OpponentUnusable, "opponents: car not usable here (redraw)"),
    (Mark::OpponentRepeatRedraw, "opponents: repeat, 29-in-32 redraw"),
    (Mark::OpponentRepeatKept, "opponents: repeat kept (draw & 31 >= 29)"),
    (
        Mark::OpponentRepeatOutOfTries,
        "opponents: repeat kept (64 redraws used)",
    ),
    (Mark::OpponentFixedColor, "opponents: the event's fixed color"),
    (Mark::OpponentRandomColor, "opponents: random color"),
    (
        Mark::OpponentDullColorRedraw,
        "opponents: color saturation < 6, second draw",
    ),
    (
        Mark::ReplacementFixedColor,
        "opponents: tuned replacement car, fixed color",
    ),
    (
        Mark::ReplacementRandomColor,
        "opponents: tuned replacement car, random color",
    ),
    (Mark::CoursePick, "random course: d % list length"),
    (
        Mark::CourseEmptyList,
        "random course: empty list (index = the draw itself)",
    ),
    (Mark::PrizeColor, "prize cars: a color draw"),
    (Mark::FreeFieldUnusable, "free-race field: car not usable here (redraw)"),
    (Mark::FreeFieldCar, "free-race field: a car"),
    (Mark::ArcadeLink, "arcade menus: the two link words"),
];

/// A pass of `m`. It names the draw site or branch in the code and does nothing.
#[inline]
pub fn mark(m: Mark) {
    let _ = m;
}

// ---------------------------------------------------------------------------------------------------------
// Draw sites with typed inputs

/// The race music: one draw per race start from the session stream; tune `d % 6` (0..5).
pub fn race_music(rng: &mut impl DrawSource) -> u8 {
    mark(Mark::MusicDraw);
    (rng.draw() % 6) as u8
}

/// The result page object's random pose: four draws from a fresh VBlank stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultPageSpin {
    /// A 12-bit angle (4096 = a full turn): `d1 & 0xFFF`.
    pub angle: u16,
    /// `(d4 & 0x7F) + 80` (80..207); the object's field +0xAC, role not traced (starts at 94).
    pub swing: u16,
}

pub fn result_page_spin(rng: &mut impl DrawSource) -> ResultPageSpin {
    mark(Mark::ResultPageSpin);
    let angle = (rng.draw() & 0xFFF) as u16;
    rng.draw();
    rng.draw();
    let swing = ((rng.draw() & 0x7F) + 0x50) as u16;
    ResultPageSpin { angle, swing }
}

/// The prize car on a single-race win or a championship won: index `d % count` into the event's prize cars.
pub fn prize_car(rng: &mut impl DrawSource, count: u32) -> u32 {
    mark(Mark::PrizeCar);
    rem_u(rng.draw(), count)
}

/// The random course (an event whose course is `none`, or a championship race with it): `courses[d % len]`.
/// `None` only for an empty list (GT2 would index with the draw itself).
pub fn random_course<T: Copy>(rng: &mut impl DrawSource, courses: &[T]) -> Option<T> {
    let d = rng.draw();
    if courses.is_empty() {
        mark(Mark::CourseEmptyList);
        return None;
    }
    mark(Mark::CoursePick);
    courses.get(rem_u(d, courses.len() as u32) as usize).copied()
}

/// The prize cars' colors (GT Mode, before an event: up to four prize cars): one draw per car, `d % colors`.
pub fn prize_colors(rng: &mut impl DrawSource, color_counts: &[u32]) -> Vec<u32> {
    color_counts
        .iter()
        .map(|&n| {
            mark(Mark::PrizeColor);
            rem_u(rng.draw(), n)
        })
        .collect()
}

/// The Arcade disc's link menu: two draws stored in the race record header (not reached on the Simulation disc).
pub fn arcade_link_words(rng: &mut impl DrawSource) -> (u32, u32) {
    mark(Mark::ArcadeLink);
    let a = rng.draw();
    (a, rng.draw())
}

// ---------------------------------------------------------------------------------------------------------
// Trackside boards

/// One item (board position) of a board set on the course.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardItem {
    /// Placed when a 12-bit draw is <= this (4095: always).
    pub chance: u16,
    /// Kind 19: never placed (the draw is still made).
    pub blocked: bool,
}

/// A board set: `slots` boards (images) to place over its items, in a shuffled order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardSet {
    pub slots: u8,
    pub items: Vec<BoardItem>,
}

/// Where a set's boards went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardPlan {
    /// The shuffle: `order[j]` = the board placed j-th.
    pub order: Vec<u8>,
    /// Per item: the board it shows, or `None`.
    pub items: Vec<Option<u8>>,
    /// Boards not placed on any item, uploaded in turn onto the set's first board (the last one stays).
    pub leftover: Vec<u8>,
}

/// The course load's board layout from the set-up's board seed (a stream of its own; kept in replays).
/// Per set: shuffle `slots` boards (draw `d % slots` until a free place), then walk the items while boards
/// remain: one draw each, placed when `d & 0xFFF <= chance` and not blocked.
pub fn place_boards(rng: &mut impl DrawSource, sets: &[BoardSet]) -> Vec<BoardPlan> {
    sets.iter()
        .map(|set| {
            let n = set.slots as u32;
            let mut buf: Vec<Option<u8>> = vec![None; n as usize];
            for k in 0..set.slots {
                loop {
                    let s = rem_u(rng.draw(), n) as usize;
                    if buf[s].is_none() {
                        buf[s] = Some(k);
                        break;
                    }
                    mark(Mark::BoardsShuffleRedraw);
                }
            }
            let order: Vec<u8> = buf.iter().map(|b| b.expect("every place filled")).collect();
            let mut j = 0usize;
            let items = set
                .items
                .iter()
                .map(|it| {
                    if j >= order.len() {
                        return None;
                    }
                    let r = rng.draw() & 0xFFF;
                    if it.blocked {
                        mark(Mark::BoardItemBlocked);
                        None
                    } else if r <= it.chance as u32 {
                        mark(Mark::BoardItemPlaced);
                        j += 1;
                        Some(order[j - 1])
                    } else {
                        mark(Mark::BoardItemRejected);
                        None
                    }
                })
                .collect();
            let leftover = order[j..].to_vec();
            if !leftover.is_empty() {
                mark(Mark::BoardLeftover);
            }
            BoardPlan { order, items, leftover }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// Opponents, colors, the free-race field

/// One car of an event's opponent list: the car (1-based entry of the car table) and its color spec
/// (0 = random, else a 6-bit code mapped to a color letter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventCar {
    pub entry: u16,
    pub color_spec: u8,
}

impl EventCar {
    /// From the event record's word: bits 0-15 the entry, bits 26-31 the color spec.
    pub const fn from_word(w: u32) -> Self {
        EventCar {
            entry: w as u16,
            color_spec: (w >> 26) as u8,
        }
    }
}

/// A car already on the grid (the player's, the second player's, earlier picks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Its list entry (0 for the player's car).
    pub entry: u16,
    pub car: u32,
}

/// A color of a car: its letter code and its 15-bit RGB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarColor {
    pub code: u8,
    pub rgb15: u16,
}

/// A picked opponent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opponent {
    pub entry: u16,
    pub car: u32,
    pub color: CarColor,
    pub color_spec: u8,
}

/// The game data an opponent pick asks for, in GT2's order (each method is one of the game's lookups: the
/// adapter makes the game's helper call there). Draws come from the same source.
pub trait FieldSource: DrawSource {
    /// How many cars the event lists (at most 16).
    fn entry_count(&mut self) -> u32;
    /// The k-th listed car.
    fn entry(&mut self, k: u32) -> EventCar;
    /// The car of a 1-based car-table entry.
    fn car(&mut self, entry: u16) -> u32;
    /// Whether the car can race here (the disc region's flag of the car).
    fn usable(&mut self, car: u32) -> bool;
    /// How many colors the car has (the list is then read with [`FieldSource::color`]).
    fn color_count(&mut self, car: u32) -> u32;
    /// The car's i-th color.
    fn color(&mut self, car: u32, i: u32) -> CarColor;
    /// The color a spec names: the spec's letter (kept as the code even when the car lacks it) and the RGB of
    /// the car's color with that letter, case-insensitive (the first color when none has it).
    fn fixed_color(&mut self, car: u32, spec: u8) -> CarColor;
    /// The color's saturation in GT2's 0..32 scale ([`saturation`]).
    fn saturation(&mut self, rgb15: u16) -> i32 {
        saturation(rgb15)
    }
    /// Observer hook: a pick attempt starts (before its draw). No effect on the result.
    fn on_attempt(&mut self) {}
    /// Observer hook: one taken car is about to be compared. No effect on the result.
    fn on_taken_check(&mut self) {}
}

/// HSV saturation of a 15-bit color in GT2's integer form: `((max - min) << 5) / max` over the 5-bit channels.
pub fn saturation(rgb15: u16) -> i32 {
    let (r, g, b) = (
        (rgb15 & 0x1F) as i32,
        ((rgb15 >> 5) & 0x1F) as i32,
        ((rgb15 >> 10) & 0x1F) as i32,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max == 0 { 0 } else { ((max - min) << 5) / max }
}

/// Redraws of a repeated opponent before a repeat is kept.
pub const OPPONENT_TRIES: u32 = 64;

/// One opponent from the event's list, not repeating the cars in `taken` if it can help it:
///
/// 1. draw `k = d % count` until the k-th listed car is usable here;
/// 2. for each taken car with the same entry or the same car: a draw, and while redraws remain (64 per pick),
///    `d & 31 < 29` starts again at 1 (so a repeat survives with chance 3/32 per match, or when the redraws run
///    out);
/// 3. the color: the event's fixed spec, or a random one of the car's colors, drawn a second time when the first
///    is dull (saturation < 6).
///
/// `None` when the event lists no cars (nothing is drawn).
pub fn pick_opponent(s: &mut impl FieldSource, taken: &[Taken]) -> Option<Opponent> {
    let n = s.entry_count();
    if n == 0 {
        mark(Mark::OpponentNoEntries);
        return None;
    }
    let mut tries = OPPONENT_TRIES;
    'pick: loop {
        let pick = loop {
            s.on_attempt();
            let k = rem_u(s.draw(), n);
            let e = s.entry(k);
            let car = s.car(e.entry);
            if s.usable(car) {
                break e;
            }
            mark(Mark::OpponentUnusable);
        };
        let can_redraw = tries > 0;
        for t in taken {
            s.on_taken_check();
            let car = s.car(pick.entry);
            if t.entry == pick.entry || t.car == car {
                let d = s.draw();
                if d & 31 < 29 && can_redraw {
                    mark(Mark::OpponentRepeatRedraw);
                    tries -= 1;
                    continue 'pick;
                }
                mark(if can_redraw {
                    Mark::OpponentRepeatKept
                } else {
                    Mark::OpponentRepeatOutOfTries
                });
            }
        }
        let car = s.car(pick.entry);
        let color = if pick.color_spec != 0 {
            mark(Mark::OpponentFixedColor);
            s.fixed_color(car, pick.color_spec)
        } else {
            mark(Mark::OpponentRandomColor);
            let count = s.color_count(car);
            let i = rem_u(s.draw(), count);
            let mut c = s.color(car, i);
            if s.saturation(c.rgb15) < 6 {
                mark(Mark::OpponentDullColorRedraw);
                let i = rem_u(s.draw(), count);
                c = s.color(car, i);
                s.saturation(c.rgb15);
            }
            c
        };
        return Some(Opponent {
            entry: pick.entry,
            car,
            color,
            color_spec: pick.color_spec,
        });
    }
}

/// The color of a tuned replacement car (an opponent whose entry names a tuned version): the event's fixed spec,
/// or one draw `d % colors` (no dull-color redraw here).
pub fn replacement_color(s: &mut impl FieldSource, car: u32, spec: u8) -> CarColor {
    if spec != 0 {
        mark(Mark::ReplacementFixedColor);
        return s.fixed_color(car, spec);
    }
    mark(Mark::ReplacementRandomColor);
    let count = s.color_count(car);
    let i = rem_u(s.draw(), count);
    s.color(car, i)
}

/// One car of a free race's field (the opponent menu's list of car-table entries): draw `list[d % len]` until
/// the car is usable; then (after the tuned-version swap the caller makes) one color draw `d % colors`.
/// Returns the list index; the color index comes from [`free_field_color`].
pub fn free_field_car(rng: &mut impl DrawSource, list: &[u16], usable: impl Fn(u16) -> bool) -> usize {
    let n = list.len() as u32;
    loop {
        let k = rem_u(rem_u(rng.draw(), n), n) as usize;
        if usable(list[k]) {
            mark(Mark::FreeFieldCar);
            return k;
        }
        mark(Mark::FreeFieldUnusable);
    }
}

/// The free-race car's color index: one draw `d % colors`.
pub fn free_field_color(rng: &mut impl DrawSource, colors: u32) -> u32 {
    rem_u(rng.draw(), colors)
}

#[cfg(test)]
mod tests;
