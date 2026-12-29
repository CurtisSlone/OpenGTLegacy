use super::*;

/// The US Sim overlay's row 0 values (rows: b0 100, k 105 %, offset 0, K 1.30,
/// cut 1.00, add 0, 90 km/h, 10-48 m, ASC 20 / 10, TCS 2.0 / 75 / 4.0, mix 100 %).
fn row0() -> AiSeedRow {
    AiSeedRow {
        brake_margin: 100,
        corner_gain_pct: 105,
        corner_offset_kmh: 100,
        steering_gain_pct: 130,
        over_limit_throttle_cut_pct: 100,
        over_limit_brake_add_pct: 0,
        lookahead_full_speed_kmh: 90,
        lookahead_min_m: 10,
        lookahead_max_m: 48,
        asc_gain_pct: 20,
        asc_threshold_pct: 10,
        tcs_slope_tenths: 20,
        tcs_knee_pct: 75,
        tcs_gain_tenths: 40,
        grip_mix_pct: 100,
        unread: 0,
    }
}

#[test]
fn ai_row_matches_the_ram_values() {
    // The AI table (Grindelwald): +0x00 4096, +0x02 4300, +0x08 5324, +0x0E 81,
    // +0x18 819, +0x1A 409, +0x1C 8192, +0x1E 3072, +0x20 16384, +0x24 4096
    let t = ai_row(&row0());
    assert_eq!(t.brake_margin.0, 4096);
    assert_eq!(t.corner_gain.0, 4300);
    assert_eq!(t.steering_gain.0, 5324);
    assert_eq!(t.lookahead_speed_scale, 81);
    assert_eq!((t.lookahead_min.0, t.lookahead_max.0), (10 << 16, 48 << 16));
    assert_eq!((t.asc_gain.0, t.asc_threshold.0), (819, 409));
    assert_eq!((t.tcs_slope.0, t.tcs_knee.0, t.tcs_gain.0), (8192, 3072, 16384));
    assert_eq!(t.grip_mix.0, 4096);
}

#[test]
fn event_scales_the_ai_table() {
    let seed = SeedBlock {
        ai_rows: [row0(); 5],
        ..Default::default()
    };
    let mut rules = EventRules {
        ai_throttle_cap: [100, 0, 50, 120],
        ai_brake_margin: [80, 100, 0, 100],
        ..Default::default()
    };
    let t = ai_table(&seed, &rules, false);
    assert_eq!(t.classes[0].brake_margin.0, 5120, "rally margin 80 -> 5120");
    assert_eq!(
        [
            t.classes[0].throttle_cap.0,
            t.classes[1].throttle_cap.0,
            t.classes[2].throttle_cap.0,
            t.classes[3].throttle_cap.0
        ],
        [4096, 4096, 2048, 4096]
    );
    rules.ai_brake_margin = [0; 4];
    assert_eq!(ai_table(&seed, &rules, true).classes[3].brake_margin.0, 4096);
}

#[test]
fn rubber_band_matches_the_formula_page() {
    // Rubber band: endurance race e[20], e[23..28] = 100, 2, 200, 100, 2, 200, 100
    let rules = EventRules {
        rubber_band: [100, 0, 1, 2, 200, 100, 2, 200, 100],
        ..Default::default()
    };
    let b = rubber_band(&rules, true);
    assert_eq!(b.scale.0, 4096);
    assert_eq!(
        (b.slow_strength.0, b.slow_start.0, b.slow_full.0),
        (81, 200 << 16, 500 << 17)
    );
    assert_eq!(
        (b.speed_strength.0, b.speed_start.0, b.speed_full.0),
        (81, 200 << 16, 500 << 17)
    );
    assert_eq!(b.reference, BandReference::Neighbor);
    assert_eq!(
        rubber_band(&rules, false),
        RubberBandParams {
            scale: Q12(4096),
            ..Default::default()
        }
    );
}

#[test]
fn tire_wear_matches_the_endurance_race() {
    // Tire wear set-up: 80, 24, 9, 2, 10, 70, 12 -> 800000, 983, 3727, -20000, 409, 700000, 491
    let rules = EventRules {
        tire_wear: [80, 24, 9, 2, 10, 70, 12],
        ..Default::default()
    };
    let w = tire_wear(&rules, false).unwrap();
    assert_eq!(
        (w.max_wear, w.loss_at_max, w.low_grip_threshold, w.new_tire_start),
        (800_000, 983, 3727, -20_000)
    );
    assert_eq!((w.cold_loss, w.knee, w.loss_at_knee), (409, 700_000, 491));
    assert_eq!(tire_wear(&rules, true), None, "never on dirt");
}

#[test]
fn seed_rebuild_matches_the_formula_page() {
    // Seed rebuild: b[0] = 8, b[1] = 2 -> 3276, 1024; speed points 0, 4, 20, 58 km/h -> x2276
    let mut b = SeedBlock {
        air_factor_tenths: 8,
        slipstream_floor_tenths: 2,
        rolling_curve_points: 2,
        steering: [100, 50, 50],
        ..Default::default()
    };
    b.rolling_curve_speed[1] = 2;
    b.rolling_curve_factor[1] = 10;
    b.rolling_resistance[0] = 1;
    let (s, c) = seed_rebuild(&b);
    assert_eq!((c.air_factor.0, c.slipstream_floor.0), (3276, 1024));
    assert_eq!(
        s.rolling_speed_curve.points,
        vec![(SpeedQ12(0), Q12(0)), (SpeedQ12(4552), Q12(40))]
    );
    assert_eq!(s.rolling_resistance[0].0, 409);
    assert_eq!(
        (c.steering.spring, c.steering.damping, c.steering.centering),
        (409_600, 20_480, 204_800)
    );
}

#[test]
fn pedal_ramps_clamp_to_one_tick() {
    let b = SeedBlock {
        pedal_ramp_centis: [3, 3, 13, 3, 3, 3],
        ..Default::default()
    };
    let r = pedal_ramps(&b, TickRate::CLASSIC);
    assert_eq!(r.throttle, [4096, 4096]);
    assert_eq!(r.brake, [1050, 4096]);
}
