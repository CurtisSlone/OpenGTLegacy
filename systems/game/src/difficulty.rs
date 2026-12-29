//! How hard the opponents are to beat (Options' "Difficulty"): how quick a field is against its
//! event's own, how near its first cars are to each other, how many of its cars have the makers' parts ([`crate::mixed::kit`]),
//! and how near the limit they drive ([`computer_driver::style::Push`]). All of it follows from the event, the setting and the
//! race's seed, before the start. Nothing here knows the player's car, place or past results.
//!
//! The numbers are in `data/ai-difficulty.tsv`.

use std::sync::OnceLock;

use career::parts::Grade;
use physics::Level;
use race::field::Level as ArcadeLevel;
use computer_driver::style::Push;

use crate::mixed::data::Profile;
use crate::mixed::pick::Dice;

const FILE: &str = include_str!("../data/ai-difficulty.tsv");
/// The format this build reads.
const VERSION: u32 = 1;

/// The first [`crate::pad::Controls::generation`] with the Difficulty row.
pub const ROW: u8 = 15;

/// The setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    /// The fields and the driving from before the setting.
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

    /// Its word in game.cfg.
    pub fn word(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
        }
    }

    pub fn parse(w: &str) -> Option<Difficulty> {
        Difficulty::ALL.into_iter().find(|d| d.word() == w)
    }

    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }

    /// Arcade's and split screen's: the race card's own level is the setting there.
    pub fn arcade(l: ArcadeLevel) -> Difficulty {
        match l {
            ArcadeLevel::Easy => Difficulty::Easy,
            ArcadeLevel::Normal => Difficulty::Normal,
            ArcadeLevel::Difficult => Difficulty::Hard,
        }
    }

    /// What it makes of a race on the physics `level` (None: knobs of the player's own, read as Professional). None: the
    /// field and the driving from before the setting.
    pub fn field(self, level: Option<Level>) -> Option<&'static Field> {
        let level = level.unwrap_or(Level::Professional);
        table().fields.iter().find(|f| f.setting == self && f.level == level)
    }
}

/// One line of the table: what a setting makes of a race on one level of physics. Shares, not percent.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub setting: Difficulty,
    pub level: Level,
    pub front: f64,
    pub limit: f64,
    pub rivals: usize,
    pub close: f64,
    pub last: f64,
    /// Of a hundred cars.
    pub tuned: usize,
    pub tiers: Vec<Grade>,
    /// The farthest kit, from 1.
    pub most: usize,
    pub push: Push,
}

impl Field {
    /// The laps on the reference courses `count` opponents should have, the quickest first, in an event whose own opponents
    /// have laps from `band.0` to `band.1`: the rivals close together, the others spread evenly behind them. `tuned`: the lap of a
    /// middling car of the event with all the parts its rules let in; where parts make that much of a car, the first is
    /// `limit` behind it.
    pub fn laps(&self, band: (f64, f64), tuned: Option<f64>, count: usize, seed: u32) -> Vec<f64> {
        let mut dice = Dice::new(seed, 6);
        let first = tuned.map_or(f64::INFINITY, |t| t * (1.0 + self.limit)).min(band.0 * (1.0 - self.front));
        let rivals = self.rivals.min(count).max(1);
        // (the others begin as far behind the last rival as the rivals are apart, at the least)
        let from = self.close * 2.0;
        let last = ((band.1 - band.0) / band.0 * self.last).max(from + self.close);
        (0..count)
            .map(|k| {
                let off = if k < rivals {
                    self.close * k as f64 / (rivals - 1).max(1) as f64
                } else {
                    let n = count - rivals;
                    let part = (last - from) / n as f64;
                    from + part * ((k - rivals) as f64 + (dice.below(1001) as f64) / 1000.0)
                };
                first * (1.0 + off)
            })
            .collect()
    }
}

/// How a lap's time changes with a car's parts, on one physics profile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    pub power: f64,
    pub weight: f64,
    pub tires: [f64; 3],
    /// A strong car has less of more power, a weak one more: this beside `power` for each e-fold of the car's own power to
    /// weight against [`MIDDLING`].
    pub strong: f64,
}

/// A middling road car's power to weight, hp a kg.
const MIDDLING: f64 = 0.197_263_98;

impl Gain {
    /// What a lap takes as a share of the time before, with the power and the weight times these and on tires of `stage`. `own`:
    /// the car's power to weight as it comes, hp a kg.
    pub fn lap(&self, own: f64, power: f64, weight: f64, stage: u8) -> f64 {
        let tires = usize::from(stage).checked_sub(1).and_then(|k| self.tires.get(k)).copied().unwrap_or(0.0);
        let more = self.power + self.strong * (own / MIDDLING).ln();
        (more * power.ln() + self.weight * weight.ln() + tires).exp()
    }
}

/// The file, read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub fields: Vec<Field>,
    /// The kits' parts (kind, stage), from the first.
    pub kits: Vec<Vec<(String, u8)>>,
    /// How much of a lap each mostly takes off, a share.
    pub about: Vec<f64>,
    pub gains: [Gain; 2],
}

static TABLE: OnceLock<Table> = OnceLock::new();

/// Another table than the shipped one for the whole run, for the tool that tries its numbers (tools/mixed-cars). Only before
/// the first race.
pub fn try_table(text: &str) -> Result<(), String> {
    TABLE.set(Table::parse(text)?).map_err(|_| "the table is in use already".to_string())
}

/// The shipped table (a build's own file always reads: a test holds it).
pub fn table() -> &'static Table {
    TABLE.get_or_init(|| {
        Table::parse(FILE).unwrap_or_else(|e| {
            crate::race::log(&format!("difficulty: {e}"));
            Table::default()
        })
    })
}

impl Table {
    pub fn parse(text: &str) -> Result<Table, String> {
        let mut t = Table::default();
        let mut version = None;
        for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
            let bad = || format!("line {}: {line:?}", n + 1);
            let num = |x: &str| x.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(bad);
            let share = |x: &str| num(x).map(|v| v / 100.0);
            let byte = |x: &str| x.parse::<u8>().map_err(|_| bad());
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["version", v] => version = v.parse::<u32>().ok(),
                ["field", setting, level, front, limit, rivals, close, last, tuned, tiers, most, bend, brake] => {
                    let grade = |c: char| match c {
                        'b' => Ok(Grade::Budget),
                        'c' => Ok(Grade::Club),
                        't' => Ok(Grade::Tuned),
                        'w' => Ok(Grade::Works),
                        _ => Err(bad()),
                    };
                    t.fields.push(Field {
                        setting: Difficulty::parse(setting).ok_or_else(bad)?,
                        level: Level::parse(level).ok_or_else(bad)?,
                        front: share(front)?,
                        limit: share(limit)?,
                        rivals: usize::from(byte(rivals)?),
                        close: share(close)?,
                        last: share(last)?,
                        tuned: usize::from(byte(tuned)?),
                        tiers: tiers.chars().map(grade).collect::<Result<_, _>>()?,
                        most: usize::from(byte(most)?),
                        push: Push { bend: byte(bend)?, brake: byte(brake)? },
                    });
                }
                ["kit", k, about, ref parts @ ..] if k.parse() == Ok(t.kits.len() + 1) => {
                    let part = |p: &&str| {
                        let (kind, stage) = p.split_once(' ').ok_or_else(bad)?;
                        let stage = byte(stage)?;
                        career::parts::part_key(kind, stage).ok_or_else(bad)?;
                        Ok((kind.to_string(), stage))
                    };
                    t.about.push(share(about)?);
                    t.kits.push(parts.iter().map(part).collect::<Result<_, String>>()?);
                }
                ["gain", profile, power, weight, a, b, c, strong] => {
                    let p = Profile::ALL.into_iter().find(|p| p.name() == profile).ok_or_else(bad)?;
                    t.gains[p as usize] = Gain { power: num(power)?, weight: num(weight)?, tires: [num(a)?, num(b)?, num(c)?], strong: num(strong)? };
                }
                _ => return Err(bad()),
            }
        }
        match version {
            Some(VERSION) => Ok(t),
            v => Err(format!("version {v:?}: this build reads {VERSION}")),
        }
    }
}

/// The opponents `field`, the quickest first, in the order of a race's entries, so that the quickest stands in front: the `own`
/// opponents a race has anyway stand from the back (entry 1 last of them), the ones beyond these behind them in their order
/// ([`crate::grid::behind`]).
pub fn lined_up<T>(field: Vec<T>, own: usize) -> Vec<T> {
    let mut field = field;
    let own = own.min(field.len());
    field[..own].reverse();
    field
}

#[cfg(test)]
mod tests;
