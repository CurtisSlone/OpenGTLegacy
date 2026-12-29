//! The race start's tables: surface tables, physics constants, the AI table, tire wear
//! and the rubber band constants, built from the race overlay's [`SeedBlock`], the set-up and the event's rule bytes.
//! GT2: ovl0 `8003C0D8` (the kind switch and the two-player options `8003B6E8` / `8003B648`), `80041DF8` (rubber
//! band), `8003BA10` (AI table, tire wear, pedal ramps) with `8003B764` (the seed rebuild).
//! No random draw (none at this step).
//!
//! The race clock and the boards' reset that GT2 does in the same call (`8003C3A0`) are the race flow's
//! ([`race::drive::race_init`]).

use classic_core::math::{div_shift, div32};

use super::spec_expand::RollingResistance;
use crate::resources::{
    AiClassRow, AiSeedRow, AiTable, BandReference, PedalRamps, PhysicsConstants, RaceSetup, RubberBandParams,
    SeedBlock, SteeringConstants, SurfaceTables, TireWearRules,
};
use race::resources::{EventRules, RaceKind, TickRate};
use classic_core::units::{CourseDistanceQ, Curve, Q12, SpeedQ12};

pub mod marks {
    //! The race-start tables' branch marks (CHARTER 7). Declared coverage is checked by gt2-fixtures'
    //! `race_tables` test against the 05357 race init.
    crate::branch_marks! {
        system = "race_tables";
        KindBandOn = Fixture, "kind switch: race / arcade / spectate: rubber band on, event wear kept";
        KindTestRun = NoFixture, "kind switch: test run: band off, event wear kept";
        KindTwoPlayer = NoFixture, "kind switch: two-player: band and wear from the two-player options";
        KindOther = NoFixture, "kind switch: other kinds: band off, wear bytes reset (wear off)";
        TwoPlayerBoost1 = NoFixture, "two-player boost 1: speed-up 15 % from 20 m, full at 500 m";
        TwoPlayerBoost2 = NoFixture, "two-player boost 2: speed-up 20 % from 10 m, full at 100 m";
        TwoPlayerWear1 = NoFixture, "two-player tire wear 1";
        TwoPlayerWear2 = NoFixture, "two-player tire wear 2";
        BandEnabled = Fixture, "rubber band: constants from the event bytes";
        BandDisabled = NoFixture, "rubber band: disabled (scale 4096)";
        BandScaleDefault = NoFixture, "rubber band: event scale byte 0 taken as 100 %";
        BandNeighbor = NoFixture, "rubber band: neighbor reference mode (event byte 22)";
        AiRowsDirt = NoFixture, "AI table: dirt course, row 4 for every class";
        AiRowsTarmac = Fixture, "AI table: tarmac, rows 0..3";
        AiCapDefault = NoFixture, "AI table: throttle cap byte 0 taken as 100 %";
        AiCapClamped = NoFixture, "AI table: throttle cap over 100 % clamped";
        AiMarginDefault = NoFixture, "AI table: brake margin byte 0 taken as 100";
        AiMarginClamped = NoFixture, "AI table: brake margin over 100 clamped";
        TireWearOn = NoFixture, "tire wear: on (event bytes, not a dirt course)";
        TireWearOff = Fixture, "tire wear: off";
        SlipstreamNoAir = NoFixture, "seed rebuild: air factor byte 0 (slipstream floor 0)";
        RollingCurveEmpty = NoFixture, "seed rebuild: rolling curve with no points";
        PedalRampClamped = Fixture, "pedal ramp: faster than one tick, clamped to 4096";
    }
}
use marks::{Branch, reach};

/// What the race start builds (one value per race; the race flow's world takes each part as a resource).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaceTables {
    pub surfaces: SurfaceTables,
    pub constants: PhysicsConstants,
    pub ai_table: AiTable,
    pub rubber_band: RubberBandParams,
    /// The event's rules as the race uses them (the two-player options and the other kinds rewrite bytes).
    pub rules: EventRules,
}

/// `8003C0D8`: everything at once, in GT2's order (kind switch, rubber band, two-player wear, seed rebuild, AI table,
/// tire wear, pedal ramps).
pub fn build(
    seed: &SeedBlock,
    line_fallback: crate::ai::lines::LineFallback,
    setup: &RaceSetup,
    rules: &EventRules,
    dirt_course: bool,
) -> RaceTables {
    let mut rules = rules.clone();
    let (band_on, wear_option) = match setup.kind {
        RaceKind::TwoPlayer => {
            reach(Branch::KindTwoPlayer);
            (
                two_player_boost(&mut rules, setup.two_player.boost),
                Some(setup.two_player.tire_wear),
            )
        }
        RaceKind::TestRun => {
            reach(Branch::KindTestRun);
            (false, None)
        }
        RaceKind::Race | RaceKind::ArcadeRace | RaceKind::Spectate => {
            reach(Branch::KindBandOn);
            (true, None)
        }
        _ => {
            reach(Branch::KindOther);
            (false, Some(0))
        }
    };
    let rubber_band = rubber_band(&rules, band_on);
    if let Some(w) = wear_option {
        two_player_wear(&mut rules, w);
    }
    let (surfaces, mut constants) = seed_rebuild(seed);
    constants.tire_wear = tire_wear(&rules, dirt_course);
    constants.pedal_ramps = [pedal_ramps(seed, setup.tick_rate); 2];
    let mut ai_table = ai_table(seed, &rules, dirt_course);
    ai_table.line_fallback = line_fallback;
    RaceTables {
        surfaces,
        constants,
        ai_table,
        rubber_band,
        rules,
    }
}

/// `8003B6E8`: the two-player boost writes the rubber band's speed-up bytes (e[26..28]); returns whether the band
/// runs.
fn two_player_boost(rules: &mut EventRules, boost: u8) -> bool {
    let (on, bytes) = match boost {
        1 => {
            reach(Branch::TwoPlayerBoost1);
            (true, [15, 20, 100])
        }
        2 => {
            reach(Branch::TwoPlayerBoost2);
            (true, [20, 10, 20])
        }
        _ => (false, [0, 0, 0]),
    };
    rules.rubber_band[6..9].copy_from_slice(&bytes);
    on
}

/// The slow car boost `boost` (0 off) as split screen's catch-up reads it: GT2's bytes for the two-player race.
pub fn catch_up(boost: u8) -> Option<RubberBandParams> {
    let mut rules = EventRules::default();
    two_player_boost(&mut rules, boost).then(|| rubber_band(&rules, true))
}

/// `8003B648`: the tire wear bytes e[29..35] for a two-player option (0 for the kinds that reset them).
fn two_player_wear(rules: &mut EventRules, option: u8) {
    rules.tire_wear = match option {
        1 => {
            reach(Branch::TwoPlayerWear1);
            [20, 25, 13, 2, 10, 16, 15]
        }
        2 => {
            reach(Branch::TwoPlayerWear2);
            [10, 25, 13, 1, 10, 8, 15]
        }
        _ => [0, 0, 100, 0, 0, 0, 0],
    };
}

/// `80041DF8`: the rubber band constants from the event bytes e[20..28].
pub fn rubber_band(rules: &EventRules, enabled: bool) -> RubberBandParams {
    if !enabled {
        reach(Branch::BandDisabled);
        return RubberBandParams {
            scale: Q12(4096),
            ..Default::default()
        };
    }
    reach(Branch::BandEnabled);
    let e = |k: usize| rules.rubber_band[k - 20] as i32;
    let scale = if e(20) == 0 {
        reach(Branch::BandScaleDefault);
        100
    } else {
        e(20)
    };
    let reference = if e(22) != 0 {
        reach(Branch::BandNeighbor);
        BandReference::Neighbor
    } else {
        BandReference::Player
    };
    RubberBandParams {
        enabled: true,
        slow_strength: Q12((e(23) << 12) / 100),
        slow_start: CourseDistanceQ(e(24) << 16),
        slow_full: CourseDistanceQ((e(25) * 5) << 17),
        speed_strength: Q12((e(26) << 12) / 100),
        speed_start: CourseDistanceQ(e(27) << 16),
        speed_full: CourseDistanceQ((e(28) * 5) << 17),
        scale: Q12((scale << 12) / 100),
        reference,
    }
}

/// `8003B764`: the seed block expanded into the surface tables and the constants (tire wear and pedal ramps are
/// [`build`]'s).
pub fn seed_rebuild(b: &SeedBlock) -> (SurfaceTables, PhysicsConstants) {
    let air = b.air_factor_tenths as i32;
    let slipstream_floor = if air == 0 {
        reach(Branch::SlipstreamNoAir);
        0
    } else {
        ((b.slipstream_floor_tenths as i32) << 12) / air
    };
    let n = b.rolling_curve_points as usize;
    if n == 0 {
        reach(Branch::RollingCurveEmpty);
    }
    let points = (0..n.min(8))
        .map(|i| {
            (
                SpeedQ12(b.rolling_curve_speed[i] as i32 * 2276),
                Q12(((b.rolling_curve_factor[i] as i32) << 12) / 1000),
            )
        })
        .collect();
    let surfaces = SurfaceTables {
        rolling_resistance: b.rolling_resistance.map(|v| Q12(((v as i32) << 12) / 10)),
        rolling_speed_curve: Curve { points },
        bump_amplitude: b.bump_amplitude.map(|v| (((v as i32) << 12) / 1000) as i16),
        bump_frequency: b.bump_frequency.map(|v| (((v as i32) << 8) / 10) as i16),
        off_road: b.off_road,
    };
    let constants = PhysicsConstants {
        air_factor: Q12((air << 12) / 10),
        slipstream_floor: Q12(slipstream_floor),
        steering: SteeringConstants {
            spring: (b.steering[0] as i32) << 12,
            damping: ((b.steering[1] as i32) << 12) / 10,
            centering: (b.steering[2] as i32) << 12,
        },
        wall_speed_loss: b.wall_speed_loss,
        pedal_ramps: [PedalRamps::default(); 2],
        pedal_steps: [0; 16],
        analog_curve: Vec::new(),
        tire_wear: None,
        abs_understeer_percent: ABS_UNDERSTEER_PERCENT,
        // the "no damage" flag is the course record's flag 4 (SLICE-E: SKELETON O11 answered); race init sets the class
        // with `resources::damage_class` once the course is known
        race_damage_class: 0,
        effects: crate::resources::EffectParams(b.effects),
        smoke_fade: [0; 16],
        vibration: [false; 2],
    };
    (surfaces, constants)
}

/// GT2 `80046E08`: the ABS target's understeer relief in percent, a constant of the race overlay's image (100).
pub const ABS_UNDERSTEER_PERCENT: u8 = 100;

/// The rolling resistance as the spec expansion's top-speed estimate reads it (tarmac and the speed curve).
pub fn rolling_for_spec(s: &SurfaceTables) -> RollingResistance {
    RollingResistance {
        tarmac: s.rolling_resistance[0].0,
        speed_curve: s.rolling_speed_curve.points.iter().map(|(x, y)| (x.0, y.0)).collect(),
    }
}

/// `8003BA10`'s last loop: the player's pedal steps per tick, `4096 x 100 / (ramp centiseconds x tick rate)`,
/// at most 4096 (instant).
pub fn pedal_ramps(b: &SeedBlock, rate: TickRate) -> PedalRamps {
    let step = |k: usize| {
        let v = div32(0x64000, b.pedal_ramp_centis[k] as i32 * rate.0 as i32) as i16;
        if v > 4096 {
            reach(Branch::PedalRampClamped);
            4096
        } else {
            v
        }
    };
    PedalRamps {
        throttle: [step(0), step(1)],
        brake: [step(2), step(3)],
        handbrake: [step(4), step(5)],
    }
}

/// `8003BA10`: tire wear from the event bytes e[29..35] (never on a dirt course).
pub fn tire_wear(rules: &EventRules, dirt_course: bool) -> Option<TireWearRules> {
    let w = rules.tire_wear.map(|v| v as i32);
    if w[0] != 0 && !dirt_course && w[5] < w[0] && w[6] < w[1] && w[2] < w[1] {
        reach(Branch::TireWearOn);
        Some(TireWearRules {
            max_wear: w[0] * 10000,
            loss_at_max: (w[1] << 12) / 100,
            low_grip_threshold: ((100 - w[2]) << 12) / 100,
            new_tire_start: -w[3] * 10000,
            cold_loss: (w[4] << 12) / 100,
            knee: w[5] * 10000,
            loss_at_knee: (w[6] << 12) / 100,
        })
    } else {
        reach(Branch::TireWearOff);
        None
    }
}

/// `8003BA10`: the AI table from the seed block's rows (row 4 for every class on a dirt course) and the event's
/// throttle cap and brake margin bytes.
pub fn ai_table(seed: &SeedBlock, rules: &EventRules, dirt_course: bool) -> AiTable {
    reach(if dirt_course {
        Branch::AiRowsDirt
    } else {
        Branch::AiRowsTarmac
    });
    let classes = core::array::from_fn(|class| {
        let row = &seed.ai_rows[if dirt_course { 4 } else { class }];
        let mut t = ai_row(row);
        let cap = percent_byte(rules.ai_throttle_cap[class], Branch::AiCapDefault, Branch::AiCapClamped);
        t.throttle_cap = Q12(((cap << 12) / 100) as i16 as i32);
        let margin = percent_byte(
            rules.ai_brake_margin[class],
            Branch::AiMarginDefault,
            Branch::AiMarginClamped,
        );
        t.brake_margin = Q12((t.brake_margin.0 * 100 / margin) as i16 as i32);
        t
    });
    AiTable {
        classes,
        ..Default::default()
    }
}

/// An event % byte as `8003BA10` reads it: 0 means 100, more than 100 is 100.
fn percent_byte(v: u8, default: Branch, clamped: Branch) -> i32 {
    match v {
        0 => {
            reach(default);
            100
        }
        101.. => {
            reach(clamped);
            100
        }
        v => v as i32,
    }
}

/// One row's entry before the event's scaling (s16 fields wrap as GT2 stores them).
fn ai_row(b: &AiSeedRow) -> AiClassRow {
    let pct = |v: u8| Q12((((v as i32) << 12) / 100) as i16 as i32);
    let tenths = |v: u8| ((v as i32) << 12) / 10;
    AiClassRow {
        brake_margin: Q12(div32(0x64000, b.brake_margin as i32) as i16 as i32),
        corner_gain: pct(b.corner_gain_pct),
        corner_offset: SpeedQ12((b.corner_offset_kmh as i32 - 100) * 1138),
        steering_gain: pct(b.steering_gain_pct),
        over_limit_throttle_cut: pct(b.over_limit_throttle_cut_pct),
        over_limit_brake_add: pct(b.over_limit_brake_add_pct),
        lookahead_speed_scale: div_shift(4096, b.lookahead_full_speed_kmh as i32 * 2276, 0) as i16 as i32,
        lookahead_min: CourseDistanceQ((b.lookahead_min_m as i32) << 16),
        lookahead_max: CourseDistanceQ((b.lookahead_max_m as i32) << 16),
        asc_gain: pct(b.asc_gain_pct),
        asc_threshold: pct(b.asc_threshold_pct),
        tcs_slope: Q12(tenths(b.tcs_slope_tenths) as i16 as i32),
        tcs_knee: pct(b.tcs_knee_pct),
        tcs_gain: Q12(tenths(b.tcs_gain_tenths)),
        grip_mix: pct(b.grip_mix_pct),
        throttle_cap: Q12(0),
    }
}

#[cfg(test)]
mod tests;
