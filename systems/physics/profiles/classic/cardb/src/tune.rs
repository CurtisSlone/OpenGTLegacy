//! A car's tune: the parts fitted and every setting (GT2's set-up, the garage car's tune), taken apart from legacy
//! gt2-cardb `tune.rs` (G2b). Values stay the raw integers the spec builder reads, each in a named field; nothing
//! here knows where GT2 keeps a byte (a save file's reader does: `game::garage`).

/// A part slot of the set-up, in GT2's set-up order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PartKind {
    Brake,
    BrakeController,
    Steer,
    Chassis,
    Engine,
    Drivetrain,
    Gear,
    Suspension,
    Lsd,
    TiresFront,
    TiresRear,
    Lightweight,
    RacingModify,
    PortPolish,
    EngineBalance,
    Displacement,
    Computer,
    NaTune,
    TurboKit,
    Flywheel,
    Clutch,
    PropellerShaft,
    Muffler,
    Intercooler,
    Asc,
    Tcs,
    Wheel,
}

impl PartKind {
    /// Every slot, in the set-up's order.
    pub const ALL: [PartKind; 27] = [
        PartKind::Brake,
        PartKind::BrakeController,
        PartKind::Steer,
        PartKind::Chassis,
        PartKind::Engine,
        PartKind::Drivetrain,
        PartKind::Gear,
        PartKind::Suspension,
        PartKind::Lsd,
        PartKind::TiresFront,
        PartKind::TiresRear,
        PartKind::Lightweight,
        PartKind::RacingModify,
        PartKind::PortPolish,
        PartKind::EngineBalance,
        PartKind::Displacement,
        PartKind::Computer,
        PartKind::NaTune,
        PartKind::TurboKit,
        PartKind::Flywheel,
        PartKind::Clutch,
        PartKind::PropellerShaft,
        PartKind::Muffler,
        PartKind::Intercooler,
        PartKind::Asc,
        PartKind::Tcs,
        PartKind::Wheel,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PartKind::Brake => "brake",
            PartKind::BrakeController => "brake_controller",
            PartKind::Steer => "steer",
            PartKind::Chassis => "chassis",
            PartKind::Engine => "engine",
            PartKind::Drivetrain => "drivetrain",
            PartKind::Gear => "gear",
            PartKind::Suspension => "suspension",
            PartKind::Lsd => "lsd",
            PartKind::TiresFront => "tires_front",
            PartKind::TiresRear => "tires_rear",
            PartKind::Lightweight => "lightweight",
            PartKind::RacingModify => "racing_modify",
            PartKind::PortPolish => "port_polish",
            PartKind::EngineBalance => "engine_balance",
            PartKind::Displacement => "displacement",
            PartKind::Computer => "computer",
            PartKind::NaTune => "na_tune",
            PartKind::TurboKit => "turbo_kit",
            PartKind::Flywheel => "flywheel",
            PartKind::Clutch => "clutch",
            PartKind::PropellerShaft => "propeller_shaft",
            PartKind::Muffler => "muffler",
            PartKind::Intercooler => "intercooler",
            PartKind::Asc => "asc",
            PartKind::Tcs => "tcs",
            PartKind::Wheel => "wheel",
        }
    }
}

/// The part fitted in each slot: the index of its row in the car database's table for that slot (the shop stage is
/// that row's own byte). Indexed by [`PartKind`].
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct PartStages(pub [u16; 27]);

impl std::fmt::Debug for PartStages {
    /// `PartStages { brake: 137, ... }`, one field per slot by name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("PartStages");
        for k in PartKind::ALL {
            d.field(k.name(), &self.get(k));
        }
        d.finish()
    }
}

impl PartStages {
    pub fn get(&self, k: PartKind) -> u16 {
        self.0[k as usize]
    }

    pub fn set(&mut self, k: PartKind, index: u16) {
        self.0[k as usize] = index;
    }
}

/// Front and rear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrontRear<T> {
    pub front: T,
    pub rear: T,
}

impl<T: Copy> FrontRear<T> {
    pub fn new(front: T, rear: T) -> Self {
        FrontRear { front, rear }
    }
}

/// The set-up flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetupFlags(pub u8);

impl SetupFlags {
    /// An opponent set-up (the power multiplier field is used).
    pub const OPPONENT: u8 = 0x01;
    /// A turbo is fitted.
    pub const TURBO: u8 = 0x02;
    /// A GT Mode set-up.
    pub const GT_MODE: u8 = 0x40;
    /// The gear ratios are held in the set-up (no refill at race start).
    pub const RATIOS_HELD: u8 = 0x80;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

/// The settings a tune holds (raw integers, GT2's steps and units).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TuneSettings {
    /// Gear ratios x1000, index 0 reverse, 1.. forward (the words past the gear count are stale).
    pub gear_ratios: [u16; 8],
    /// Final drive x1000.
    pub final_drive: u16,
    /// The auto setting (target speed / 10 km/h).
    pub auto_gear_level: u8,
    /// The AWD split byte.
    pub awd_split: u8,
    /// Brake balance steps.
    pub brake_balance: FrontRear<u8>,
    /// Downforce, Cl x100.
    pub downforce: FrontRear<u8>,
    /// The turbo shape bytes: stage 1 boost, rpm, lag; stage 2 boost, rpm, lag.
    pub turbo: [u8; 6],
    /// Camber, 0.1 degree.
    pub camber: FrontRear<u8>,
    /// Ride height, mm.
    pub ride_height: FrontRear<u8>,
    /// Toe, 128 = 0.
    pub toe: FrontRear<u8>,
    /// Spring position.
    pub spring: FrontRear<u8>,
    /// The damper speed scale bytes.
    pub damper_scale: FrontRear<u8>,
    /// Damper steps: bound front low / high, rebound front low / high, bound rear low / high, rebound rear low / high.
    pub dampers: [u8; 8],
    /// Stabilizer steps.
    pub stabilizer: FrontRear<u8>,
    /// LSD initial torque steps.
    pub lsd_initial: FrontRear<u8>,
    /// LSD acceleration locking.
    pub lsd_accel: FrontRear<u8>,
    /// LSD deceleration locking.
    pub lsd_decel: FrontRear<u8>,
    /// Stability control step.
    pub asc: u8,
    /// Traction control step.
    pub tcs: u8,
}

/// What a spec build writes back into a stored set-up, and the gearbox fit's record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TuneWriteBack {
    /// The engine's sound set.
    pub engine_sound: u16,
    /// The muffler stage, + 4 with a turbo.
    pub muffler_sound: u8,
    /// The maker byte.
    pub maker: u8,
    pub flags: SetupFlags,
    /// The gearbox fit's auto level.
    pub fit_auto_level: u8,
    /// The fit's final drive x1000.
    pub fit_final_drive: u16,
    /// The fit's tire stages front, rear.
    pub fit_tire_stage: FrontRear<u16>,
    /// The last halfword (no reader found; kept so a read set-up stays whole).
    pub unknown_82: u16,
}

/// A tune: the parts fitted and the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tune {
    /// The set-up's first word: the wheel row and its variant (`row | variant << 8`).
    pub wheel: u32,
    pub parts: PartStages,
    /// Opponents only: the power multiplier.
    pub power_multiplier: u16,
    pub settings: TuneSettings,
    pub write_back: TuneWriteBack,
}
