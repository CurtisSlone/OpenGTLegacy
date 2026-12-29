//! Graded parts: a part of a brand carries modifiers on top of GT2's own effect, and a
//! serial number that says all of it. Pure rules: the tables ([`table`]), the engine's vendors ([`vendor`]), the other parts' makers ([`makers`]), the serial
//! ([`serial`]) and the roll ([`roll`](mod@roll)). Nothing here knows a car, a save or the physics; the game turns [`Totals`] into what its
//! physics reads.

pub mod exclusive;
pub mod kinds;
pub mod kit;
pub mod makers;
pub mod oneoff;
pub mod prize;
pub mod roll;
pub mod serial;
pub mod stock;
pub mod table;
pub mod vendor;

pub use kit::PieceId;
pub use oneoff::OneOff;
pub use roll::{price, quality, roll};
pub use serial::{decode, serial};
pub use table::{BRANDS, Brand, Family, MODS, ModDef, brand, mods_of, part_key, part_of_key};

/// A part's grade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grade {
    /// GT2's own part, no modifiers.
    Standard,
    Tuned,
    Works,
    /// A piece of a kit ([`kit`]).
    Kit,
    /// A maker's dealer's, for one model line ([`exclusive`]).
    Exclusive,
    /// Cheap: less than GT2's part gives, and one thing done well ([`vendor`]).
    Budget,
    /// About what GT2's part gives, its own way.
    Club,
    /// Made up by the game, one copy in one period ([`oneoff`]).
    OneOff,
}

impl Grade {
    pub fn code(self) -> u8 {
        match self {
            Grade::Standard => 0,
            Grade::Tuned => 1,
            Grade::Works => 2,
            Grade::Kit => 3,
            Grade::Exclusive => 4,
            Grade::Budget => 5,
            Grade::Club => 6,
            Grade::OneOff => 7,
        }
    }

    pub fn of(code: u8) -> Option<Grade> {
        Some(match code {
            0 => Grade::Standard,
            1 => Grade::Tuned,
            2 => Grade::Works,
            3 => Grade::Kit,
            4 => Grade::Exclusive,
            5 => Grade::Budget,
            6 => Grade::Club,
            7 => Grade::OneOff,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Grade::Standard => "Standard",
            Grade::Tuned => "Tuned",
            Grade::Works => "Works",
            Grade::Kit => "Kit",
            Grade::Exclusive => "Exclusive",
            Grade::Budget => "Budget",
            Grade::Club => "Club",
            Grade::OneOff => "One-off",
        }
    }
}

/// What a modifier changes. The unit of its amount is in [`Effect::unit`]; more is always more of the thing named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    /// Torque above the torque peak, full from the power peak on.
    PeakPower,
    /// Torque below the torque peak.
    LowTorque,
    /// Torque at every engine speed (a drivetrain that loses less).
    AllTorque,
    /// The power band's place, up or down.
    Band,
    RevLimit,
    /// How fast the revs rise and fall.
    RevResponse,
    Boost,
    /// The engine speed the boost is full at.
    Spool,
    /// How long the boost takes to follow the throttle.
    Lag,
    ShiftTime,
    LsdLock,
    /// The range of the part's own settings.
    SettingRange,
    BrakeBalanceRange,
    RollStiffness,
    CenterOfGravity,
    UnsprungWeight,
    Weight,
    TireGrip,
    TireWear,
    /// The length of a new tire's cold phase.
    WarmUp,
    /// [`Effect::Band`], [`Effect::RevLimit`] and [`Effect::Spool`] as shares of the car's own power peak's speed, rev
    /// limit and full boost's speed (the exclusives' amounts).
    BandShare,
    RevLimitShare,
    SpoolShare,
    /// Torque, so power too, at low, middle or high revs only ([`vendor::When`]).
    LowRevs,
    MiddleRevs,
    HighRevs,
    /// The kinds GT2 never sold ([`kinds`]): weight put in on purpose, outside the weight cap.
    BallastWeight,
    /// How far the ballast is from the rear axle toward the front one.
    BallastPlace,
    /// The stabilizers' rate at one end.
    FrontRoll,
    RearRoll,
    /// Hundredths of GT2's lift and drag coefficients times 100 (700: 0.07).
    FrontDownforce,
    RearDownforce,
    Drag,
    /// The final drive's ratio (more: shorter gears).
    FinalDrive,
    /// What the wheels take to turn.
    WheelInertia,
    /// The electronics ([`makers`]): how little slide the stability control takes before it brakes a wheel, and how hard it
    /// brakes it.
    AscEarly,
    AscHard,
    /// How soon the traction control cuts the throttle in a corner, and how much of it.
    TcsEarly,
    TcsHard,
    /// Brake strength to the front (less: to the rear).
    BrakeBias,
    /// What the yaw control moves to the outer wheel.
    YawForce,
    /// The rev limit, with the speed the automatic gearbox shifts at when it goes down ([`kinds::REVS`]).
    Limiter,
}

/// The save's number of the first of [`Effect::OF_KINDS`] (the numbers under it are [`Effect::ALL`]'s, and room for more).
const KINDS_FROM: u8 = 40;

/// The unit of an effect's amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Hundredths of a percent.
    Percent,
    Rpm,
    /// Grams.
    Grams,
    /// Micrometers.
    Micrometers,
    /// Hundredths of a hundredth of a coefficient.
    Coefficient,
}

impl Effect {
    pub const ALL: [Effect; 26] = [
        Effect::PeakPower,
        Effect::LowTorque,
        Effect::AllTorque,
        Effect::Band,
        Effect::RevLimit,
        Effect::RevResponse,
        Effect::Boost,
        Effect::Spool,
        Effect::Lag,
        Effect::ShiftTime,
        Effect::LsdLock,
        Effect::SettingRange,
        Effect::BrakeBalanceRange,
        Effect::RollStiffness,
        Effect::CenterOfGravity,
        Effect::UnsprungWeight,
        Effect::Weight,
        Effect::TireGrip,
        Effect::TireWear,
        Effect::WarmUp,
        Effect::BandShare,
        Effect::RevLimitShare,
        Effect::SpoolShare,
        Effect::LowRevs,
        Effect::MiddleRevs,
        Effect::HighRevs,
    ];

    /// The effects of the kinds GT2 never sold and of the electronics, numbered from [`KINDS_FROM`].
    pub const OF_KINDS: [Effect; 16] = [
        Effect::BallastWeight,
        Effect::BallastPlace,
        Effect::FrontRoll,
        Effect::RearRoll,
        Effect::FrontDownforce,
        Effect::RearDownforce,
        Effect::Drag,
        Effect::FinalDrive,
        Effect::WheelInertia,
        Effect::AscEarly,
        Effect::AscHard,
        Effect::TcsEarly,
        Effect::TcsHard,
        Effect::BrakeBias,
        Effect::YawForce,
        Effect::Limiter,
    ];

    pub fn unit(self) -> Unit {
        match self {
            Effect::Band | Effect::RevLimit | Effect::Spool | Effect::Limiter => Unit::Rpm,
            Effect::Weight | Effect::BallastWeight => Unit::Grams,
            Effect::CenterOfGravity => Unit::Micrometers,
            Effect::FrontDownforce | Effect::RearDownforce | Effect::Drag => Unit::Coefficient,
            _ => Unit::Percent,
        }
    }

    /// The save's number of it: never reused, never renumbered.
    pub fn code(self) -> u8 {
        let of_kinds = || Effect::OF_KINDS.iter().position(|e| *e == self).map(|i| KINDS_FROM + i as u8);
        Effect::ALL.iter().position(|e| *e == self).map(|i| i as u8).or_else(of_kinds).unwrap_or(0)
    }

    pub fn of(code: u8) -> Option<Effect> {
        let of_kinds = || Effect::OF_KINDS.get(usize::from(code.checked_sub(KINDS_FROM)?)).copied();
        Effect::ALL.get(usize::from(code)).copied().or_else(of_kinds)
    }
}

/// One modifier as rolled: which, how strong (its serial step), and the amounts that gave. The amounts are kept, so a
/// later change of the tables never changes a part somebody owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modifier {
    /// The modifier's serial key ([`ModDef::key`]).
    pub key: char,
    /// 0 to 31.
    pub step: u8,
    /// What it changes: the gain, and the loss of a trade-off.
    pub effects: Vec<(Effect, i32)>,
}

/// A graded part's identity beside its kind and stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Make {
    /// The brand's serial key (an exclusive's: `X` and its line's key).
    pub brand: String,
    /// The tables its serial was made from.
    pub generation: u8,
    pub mods: Vec<Modifier>,
    /// The kit piece it is: its modifiers are the kit's, not rolled.
    pub kit: Option<PieceId>,
    /// What makes it a one-off.
    pub one_off: Option<OneOff>,
}

impl Make {
    /// Its grade (Standard: its brand is not known).
    pub fn grade(&self) -> Grade {
        match self.kit {
            _ if self.one_off.is_some() => Grade::OneOff,
            Some(_) => Grade::Kit,
            None if exclusive::line_of_brand(&self.brand).is_some() => Grade::Exclusive,
            None => brand(&self.brand).map_or(Grade::Standard, |b| b.grade),
        }
    }
}

/// The parts whose settings a setting range opens wider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RangeOf {
    Suspension,
    Transmission,
    Lsd,
    /// The brake balance.
    Brakes,
}

impl RangeOf {
    pub const ALL: [RangeOf; 4] = [RangeOf::Suspension, RangeOf::Transmission, RangeOf::Lsd, RangeOf::Brakes];

    /// Its part kind.
    pub fn kind(self) -> &'static str {
        match self {
            RangeOf::Suspension => "suspension",
            RangeOf::Transmission => "transmission",
            RangeOf::Lsd => "lsd",
            RangeOf::Brakes => "brakes",
        }
    }

    fn code(self) -> usize {
        RangeOf::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }
}

/// The modifiers of a car's fitted parts added up, by effect; the setting ranges by the part they open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    sums: std::collections::BTreeMap<Effect, i32>,
    ranges: std::collections::BTreeMap<RangeOf, i32>,
}

/// `CODE:AMOUNT` with commas between, in effect order, then the ranges as `rCODE:AMOUNT` (a drive request's word).
impl std::fmt::Display for Totals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sums = self.sums.iter().map(|(e, v)| format!("{}:{v}", e.code()));
        let all: Vec<String> = sums.chain(self.ranges.iter().map(|(r, v)| format!("r{}:{v}", r.code()))).collect();
        f.write_str(&all.join(","))
    }
}

impl std::str::FromStr for Totals {
    type Err = String;

    fn from_str(s: &str) -> Result<Totals, String> {
        let mut t = Totals::default();
        let mut one = |w: &str| {
            let (e, v) = w.split_once(':')?;
            let v = v.parse().ok()?;
            match e.strip_prefix('r') {
                Some(r) => t.ranges.insert(*RangeOf::ALL.get(r.parse::<usize>().ok()?)?, v),
                None => t.sums.insert(Effect::of(e.parse().ok()?)?, v),
            };
            Some(())
        };
        for w in s.split(',') {
            one(w).ok_or_else(|| format!("part modifiers {s:?}: {w:?} is not EFFECT:AMOUNT"))?;
        }
        Ok(t)
    }
}

impl Totals {
    /// The modifiers of a car's fitted `parts` (kind, make), with what their kits ([`kit`]) and two and three parts of
    /// one vendor ([`vendor::matching`]) add.
    pub fn of<'a>(parts: impl Iterator<Item = (&'a str, &'a Make)>) -> Totals {
        let parts: Vec<(&str, &Make)> = parts.collect();
        let mut t = Totals::default();
        let on = |k: u8| kit::count(k, parts.iter().map(|(_, m)| *m));
        for (kind, m) in &parts {
            let whole = m.kit.and_then(|id| Some(on(id.kit) == id.kit()?.pieces.len() as u8)).unwrap_or(false);
            for m in m.mods.iter().filter(|m| !(whole && m.key == kit::COST)) {
                m.effects.iter().for_each(|&(e, v)| t.put(kind, e, v));
            }
        }
        for (k, i) in kit::KITS.iter().zip(0u8..) {
            let n = on(i);
            for b in k.bonuses.iter().filter(|b| b.pieces <= n) {
                b.effects.iter().for_each(|&(kind, e, v)| t.put(kind, e, v));
            }
        }
        for (e, v) in vendor::matching(parts.iter().copied()) {
            t.put("", e, v);
        }
        t.sums.retain(|_, v| *v != 0);
        t.ranges.retain(|_, v| *v != 0);
        t
    }

    fn put(&mut self, kind: &str, e: Effect, v: i32) {
        let t = if matches!(e, Effect::SettingRange | Effect::BrakeBalanceRange) {
            // (the brake controller has the setting the brakes open)
            let of = if kind == "brake_controller" { "brakes" } else { kind };
            let Some(r) = RangeOf::ALL.into_iter().find(|r| r.kind() == of) else { return };
            self.ranges.entry(r).or_default()
        } else {
            self.sums.entry(e).or_default()
        };
        *t = t.saturating_add(v);
    }

    /// Adds what the settings of the parts on the car give ([`kinds::Dial::effects`]).
    pub fn add(&mut self, more: impl IntoIterator<Item = (Effect, i32)>) {
        more.into_iter().for_each(|(e, v)| self.put("", e, v));
        self.sums.retain(|_, v| *v != 0);
    }

    /// The total of `e` in its unit (0: nothing changes it).
    pub fn get(&self, e: Effect) -> i32 {
        self.sums.get(&e).copied().unwrap_or(0)
    }

    /// How much wider `r`'s settings go, in hundredths of a percent.
    pub fn range(&self, r: RangeOf) -> i32 {
        self.ranges.get(&r).copied().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.sums.is_empty() && self.ranges.is_empty()
    }
}

#[cfg(test)]
mod tests;
