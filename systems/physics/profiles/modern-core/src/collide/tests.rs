use super::*;

#[test]
fn segments_cross() {
    assert_eq!(
        cross_segments([0.0, -1.0], [0.0, 1.0], [-1.0, 0.0], [1.0, 0.0]),
        Some(0.5)
    );
    assert_eq!(cross_segments([0.0, 1.0], [0.0, 2.0], [-1.0, 0.0], [1.0, 0.0]), None);
}

#[test]
fn a_car_driving_into_a_wall_stops_at_it() {
    let p = ModernParams {
        mass: 1000.0,
        yaw_inertia: 4000.0,
        box_front: 2.0,
        box_rear: 2.0,
        box_half_width: 0.9,
        ..Default::default()
    };
    let g = ModernGlobals::default();
    // a wall across y = 5; the car heading +y (heading 0) at 20 m/s, its front 0.3 m from the wall
    let w = Walls {
        sections: vec![vec![[-10.0, 5.0, 10.0, 5.0]]],
        prev: vec![0],
        next: vec![0],
        ..Default::default()
    };
    let mut car = ModernCar {
        pos: [0.0, 2.7, 0.0],
        vel: [0.0, 20.0, 0.0],
        ..Default::default()
    };
    let dt = 1.0 / 120.0;
    let mut hits = 0;
    for _ in 0..12 {
        let before = ([car.pos[0], car.pos[1]], car.heading);
        car.pos[0] += car.vel[0] * dt;
        car.pos[1] += car.vel[1] * dt;
        car.heading += car.yaw_rate * dt;
        car.contacts = Default::default();
        walls(&mut car, &p, &g, &w, before, &mut Vec::new());
        hits += car.contacts.wall as u32;
        // no corner is ever past the wall
        for c in corners(&p, [car.pos[0], car.pos[1]], car.heading) {
            assert!(c[1] <= 5.0 + 1e-9, "a corner went through the wall: {c:?}");
        }
    }
    assert!(hits >= 1);
    assert!(
        car.vel[1] <= 0.5,
        "stopped at the wall (a little rebound at most): {}",
        car.vel[1]
    );
}

#[test]
fn gt2_walls_remove_the_normal_speed_cost_the_scrape_and_keep_the_yaw() {
    let p = ModernParams {
        mass: 1000.0,
        yaw_inertia: 4000.0,
        box_front: 2.0,
        box_rear: 2.0,
        box_half_width: 0.9,
        ..Default::default()
    };
    let g = ModernGlobals {
        wall_model: WallModel::Gt2,
        wall_yaw_share: 0.0,
        wall_loss_scale: 1.0,
        ..ModernGlobals::default()
    };
    // tarmac: a full level at 120 km/h, 40 % lost
    let w = Walls {
        sections: vec![vec![[-50.0, 5.0, 50.0, 5.0]]],
        prev: vec![0],
        next: vec![0],
        scrape_speed: 120.0 * 1138.0 / 4096.0,
        scrape_loss: 0.4,
        whole: None,
    };
    // 30 m/s along +x, 10 m/s into the wall (+y), turning at 0.2 rad/s, the front-left corner just short of it
    let mut car = ModernCar {
        pos: [0.0, 4.0, 0.0],
        vel: [30.0, 10.0, 0.0],
        yaw_rate: 0.2,
        heading: -core::f64::consts::FRAC_PI_2,
        ..Default::default()
    };
    let before = ([car.pos[0], car.pos[1]], car.heading);
    car.pos[1] += 0.2;
    walls(&mut car, &p, &g, &w, before, &mut Vec::new());
    assert!(car.contacts.wall);
    assert_eq!(car.yaw_rate, 0.2, "GT2 leaves the yaw rate alone");
    assert!(car.vel[1].abs() < 1e-9, "the normal speed is removed: {}", car.vel[1]);
    // dv = 10 m/s = 36 km/h -> level 0.3 -> x (1 - 0.12)
    let lv = 10.0 / (120.0 * 1138.0 / 4096.0);
    assert!((car.vel[0] - 30.0 * (1.0 - 0.4 * lv)).abs() < 1e-9, "{}", car.vel[0]);
    assert!((car.scrape_level - lv).abs() < 1e-12);
}

fn rigid_params(mass: f64) -> ModernParams {
    ModernParams {
        mass,
        yaw_inertia: mass * 1.3,
        box_front: 2.0,
        box_rear: 2.0,
        box_half_width: 0.9,
        ..Default::default()
    }
}

#[test]
fn rigid_square_rear_end_conserves_momentum_honors_mass_and_adds_no_yaw() {
    let g = ModernGlobals {
        car_model: CarModel::Rigid,
        ..ModernGlobals::default()
    };
    let (pa, pb) = (rigid_params(1000.0), rigid_params(1500.0));
    // a 10 m/s faster, straight behind b, 5 cm into it (heading 0 = forward +y)
    let mut a = ModernCar {
        pos: [0.0, 0.0, 0.0],
        vel: [0.0, 40.0, 0.0],
        ..Default::default()
    };
    let mut b = ModernCar {
        pos: [0.0, 3.95, 0.0],
        vel: [0.0, 30.0, 0.0],
        ..Default::default()
    };
    let before = [([0.0, -0.33], 0.0), ([0.0, 3.7], 0.0)];
    pair_rigid(&mut a, &pa, &mut b, &pb, before, &g);
    assert!(a.contacts.car && b.contacts.car);
    let p0 = 1000.0 * 40.0 + 1500.0 * 30.0;
    let p1 = 1000.0 * a.vel[1] + 1500.0 * b.vel[1];
    assert!((p1 - p0).abs() < 1e-6, "momentum {p0} -> {p1}");
    // the restitution at 10 m/s: e = 0.1 + 0.35 exp(-10/3)
    let e = 0.1 + 0.35 * crate::math::exp(-10.0f64 / 3.0);
    assert!(
        (b.vel[1] - a.vel[1] - 10.0 * e).abs() < 1e-6,
        "separating at e x closing: {} {}",
        a.vel[1],
        b.vel[1]
    );
    // the lighter car changes speed 1.5 x the heavier's
    assert!(((40.0 - a.vel[1]) / (b.vel[1] - 30.0) - 1.5).abs() < 1e-9);
    assert!(
        a.yaw_rate.abs() < 1e-12 && b.yaw_rate.abs() < 1e-12,
        "no yaw from a square hit: {} {}",
        a.yaw_rate,
        b.yaw_rate
    );
    assert!(
        (a.contacts.impact - 20.0).abs() < 1e-9,
        "impact 2 x the closing speed: {}",
        a.contacts.impact
    );
}

#[test]
fn rigid_offset_hit_yaws_by_the_lever_arm_and_resting_contact_does_not_bounce() {
    let g = ModernGlobals {
        car_model: CarModel::Rigid,
        ..ModernGlobals::default()
    };
    let p = rigid_params(1200.0);
    // a's nose on b's rear right corner only (a 1.2 m to b's right... b's right is -x at heading 0)
    let mut a = ModernCar {
        pos: [-1.2, 0.0, 0.0],
        vel: [0.0, 35.0, 0.0],
        ..Default::default()
    };
    let mut b = ModernCar {
        pos: [0.0, 3.95, 0.0],
        vel: [0.0, 30.0, 0.0],
        ..Default::default()
    };
    pair_rigid(&mut a, &p, &mut b, &p, [([-1.2, -0.3], 0.0), ([0.0, 3.7], 0.0)], &g);
    assert!(a.yaw_rate != 0.0 && b.yaw_rate != 0.0);
    // b is pushed at its rear right: its nose turns right (negative yaw: positive turns left)
    assert!(b.yaw_rate < 0.0, "{}", b.yaw_rate);
    // two cars side by side at the same speed, touching: no bounce, no impulse
    let mut c = ModernCar {
        pos: [0.0, 0.0, 0.0],
        vel: [0.0, 30.0, 0.0],
        ..Default::default()
    };
    let mut d = ModernCar {
        pos: [1.79, 0.0, 0.0],
        vel: [0.0, 30.0, 0.0],
        ..Default::default()
    };
    pair_rigid(&mut c, &p, &mut d, &p, [([0.0, -0.25], 0.0), ([1.79, -0.25], 0.0)], &g);
    assert_eq!((c.vel[0], d.vel[0], c.yaw_rate, d.yaw_rate), (0.0, 0.0, 0.0, 0.0));
}

#[test]
fn gt2_car_contacts_meet_at_the_mean_normal_speed_without_yaw() {
    let p = ModernParams {
        mass: 1200.0,
        yaw_inertia: 2000.0,
        box_front: 2.0,
        box_rear: 2.0,
        box_half_width: 0.9,
        ..Default::default()
    };
    let g = ModernGlobals {
        car_model: CarModel::Gt2,
        side_push_force: 0.0,
        car_yaw_share: 0.0,
        ..ModernGlobals::default()
    };
    // b just ahead of a along +y (heading 0 = forward +y), a closing at 4 m/s
    let mut a = ModernCar {
        pos: [0.3, 0.0, 0.0],
        vel: [0.0, 24.0, 0.0],
        yaw_rate: 0.1,
        ..Default::default()
    };
    let mut b = ModernCar {
        pos: [0.0, 3.9, 0.0],
        vel: [0.0, 20.0, 0.0],
        ..Default::default()
    };
    pair(&mut a, &p, &mut b, &p, [1.0, 1.0], &g);
    assert!(a.contacts.car && b.contacts.car);
    assert!(
        (a.vel[1] - 22.0).abs() < 1e-9 && (b.vel[1] - 22.0).abs() < 1e-9,
        "{} {}",
        a.vel[1],
        b.vel[1]
    );
    assert_eq!((a.yaw_rate, b.yaw_rate), (0.1, 0.0));
    assert!(
        (a.contacts.impact - 8.0).abs() < 1e-9,
        "GT2's 164 x |imp| = 4 x 2 m/s on the 41 scale: {}",
        a.contacts.impact
    );
}

/// A car with GT2-like proportions driven at `speed` m/s into a rigid wall along y = 5 at `angle` degrees to it
/// (90 = square on), its leading corner 5 cm off. Returns the most the yaw rate changed in one step and the speed
/// into the wall at the first hit.
fn rigid_wall_hit(angle: f64, speed: f64) -> (f64, f64) {
    let p = ModernParams {
        mass: 1200.0,
        yaw_inertia: 1800.0,
        box_front: 2.2,
        box_rear: 2.2,
        box_half_width: 0.9,
        ..Default::default()
    };
    let g = ModernGlobals::generation(11);
    assert_eq!(g.wall_model, WallModel::Rigid);
    let w = Walls {
        sections: vec![vec![[-100.0, 5.0, 100.0, 5.0]]],
        prev: vec![0],
        next: vec![0],
        ..Default::default()
    };
    // heading 0 drives +y, square on; turn it so the path meets the wall at `angle`
    let heading = (90.0 - angle).to_radians();
    let f = forward(heading);
    let mut car = ModernCar { heading, vel: [f[0] * speed, f[1] * speed, 0.0], ..Default::default() };
    let top = corners(&p, [0.0, 0.0], heading).iter().fold(f64::MIN, |m, c| m.max(c[1]));
    car.pos[1] = 4.95 - top;
    let into = speed * angle.to_radians().sin();
    let dt = 1.0 / 360.0;
    let mut most: f64 = 0.0;
    for _ in 0..360 {
        let before = ([car.pos[0], car.pos[1]], car.heading);
        car.pos[0] += car.vel[0] * dt;
        car.pos[1] += car.vel[1] * dt;
        car.heading += car.yaw_rate * dt;
        car.contacts = Default::default();
        let r = car.yaw_rate;
        walls(&mut car, &p, &g, &w, before, &mut Vec::new());
        most = most.max((car.yaw_rate - r).abs());
        for c in corners(&p, [car.pos[0], car.pos[1]], car.heading) {
            assert!(c[1] <= 5.0 + 1e-6, "a corner went through the wall: {c:?}");
        }
    }
    (most, into)
}

#[test]
fn a_rigid_wall_hit_turns_the_car_by_the_angle_and_the_speed() {
    let g = ModernGlobals::generation(11);
    // square on: the wall meets the nose in the middle and does not turn the car
    let (flat, _) = rigid_wall_hit(90.0, 20.0);
    assert!(flat < 1e-6, "a square hit turned the car: {flat}");
    // a glancing scrape at 216 km/h: the speed into the wall is small, so is the turn
    let (glance, into) = rigid_wall_hit(5.0, 60.0);
    assert!(glance <= g.wall_turn_per * into + 1e-9, "glancing {glance} rad/s against {}", g.wall_turn_per * into);
    // a 30 degree hit at 144 km/h turns it hard, up to the cap
    let (steep, _) = rigid_wall_hit(30.0, 40.0);
    assert!(steep <= g.wall_turn_limit + 1e-9 && steep > 3.0 * glance, "steep {steep}, glancing {glance}");
    // the same angle slower turns it less
    let (slow, _) = rigid_wall_hit(30.0, 10.0);
    assert!(slow < steep, "slow {slow}, fast {steep}");
}

#[test]
fn round_cars_miss_where_square_corners_would_touch() {
    let p = ModernParams { box_front: 2.0, box_rear: 2.0, box_half_width: 0.9, ..Default::default() };
    // b diagonally off a's front left corner, its rear right corner 0.1 m into a's corner square
    let a = outline(&p, [0.0, 0.0], 0.0, 0.25);
    let at = |cut| outline(&p, [1.7, 3.9], 0.0, cut);
    let (sa, sb) = (outline(&p, [0.0, 0.0], 0.0, 0.0), at(0.0));
    assert!(outline_overlap(&sa, 0.0, &sb, 0.0).is_some(), "square corners touch");
    assert!(outline_overlap(&a, 0.0, &at(0.25), 0.0).is_none(), "cut corners pass");
    // side by side, overlapping 0.1 m: both models touch, along the side
    let c = outline(&p, [1.7, 0.0], 0.0, 0.25);
    let (d, n) = outline_overlap(&a, 0.0, &c, 0.0).unwrap();
    assert!((d - 0.1).abs() < 1e-9 && n[0].abs() > 0.99, "{d} {n:?}");
}
