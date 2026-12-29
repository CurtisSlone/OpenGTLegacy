//! A race's set-up for the core.
//!
//! [`level_tires`] puts the level's tire rules and cold tires into a world after it is built. [`init`] runs at the
//! first tick: each car's parameters from its expanded spec, the walls and rolling tables from the course and the
//! race's constants, and every car taken over from the shared components.

use crate::car::{ModernCar, Rolling};
use crate::collide::Walls;
use crate::params::{self, ModernParams};
use crate::project::{snapshot, take_over};
use crate::settings::ModernGlobals;
use crate::curve;
use crate::state::{Pose, modern_of_mut};

use classic_core::units::Classic;
use profile_classic::world::World;

/// The level's tires in a race, put into the world after it is built and before its first tick: GT2's
/// endurance rules where the event has none (`wear_races`; never on a dirt course), and every car on new tires of the
/// level's cold start (`wear_cold`).
pub fn level_tires(w: &mut World<Classic>, g: &ModernGlobals) {
    use race::resources::EventRules;
    use profile_classic::resources::TireWear;
    if g.wear_races && w.race.constants.tire_wear.is_none() {
        let rules = EventRules { tire_wear: TireWear::ENDURANCE, ..EventRules::default() };
        let dirt = w.race.course.as_ref().is_some_and(|c| c.dirt);
        w.race.constants.tire_wear = profile_classic::physics::race_tables::tire_wear(&rules, dirt);
    }
    let Some(r) = &mut w.race.constants.tire_wear else { return };
    r.new_tire_start = (f64::from(r.new_tire_start) * g.wear_cold).round() as i32;
    let r = *r;
    for i in 0..w.car_count() {
        let own = w.cars.spec.rows[i].tire_wear.cold_start;
        w.cars.tires.rows[i].wear.0 = [r.for_car(own).new_tire_start; 4];
    }
}

/// The race's set-up for the core's cars (first tick): parameters from the expanded specs, the walls, the
/// rolling tables. The world must hold the core ([`crate::state::select`]).
pub fn init(w: &mut World<Classic>) {
    let n = w.car_count();
    let race = &w.race;
    let params: Vec<ModernParams> = (0..n)
        .map(|i| {
            let s = &w.cars.spec.rows[i];
            let row = &race.ai_table.classes[s.ai.drive_class as usize & 3];
            let mut p = ModernParams::from_classic(s, row);
            // the set-up's damper positions (modern's damper range)
            if let Some(c) = race.damper_clicks.get(i) {
                for a in 0..2 {
                    p.tires[a].damper_position = [c[a][0].position(), c[a][1].position()];
                }
            }
            p
        })
        .collect();
    let rolling = Rolling {
        per_surface: core::array::from_fn(|k| race.surfaces.rolling_resistance[k].0 as f64 / 4096.0),
        speed: curve::Curve::new(
            race.surfaces
                .rolling_speed_curve
                .points
                .iter()
                .map(|(x, y)| (x.0 as f64 / 4096.0, y.0 as f64 / 4096.0))
                .collect(),
        ),
    };
    let mut walls = race.course.as_deref().map(Walls::from_course).unwrap_or_default();
    {
        let dirt = race.course.as_deref().is_some_and(|k| k.dirt);
        let wl = race.constants.wall_speed_loss;
        let [kmh, keep] = if dirt { wl.dirt } else { wl.tarmac };
        walls.scrape_speed = kmh as f64 * 1138.0 / 4096.0;
        walls.scrape_loss = (100.0 - keep as f64) / 100.0;
    }
    let mut cars = vec![ModernCar::default(); n];
    for i in 0..n {
        take_over(&mut cars[i], &params[i], w, i);
    }
    let written = (0..n).map(|i| snapshot(w, i)).collect();
    let m = modern_of_mut(&mut w.race.modern).expect("modern selected");
    m.globals.side_push_dt = 1.0 / m.rate.max(1) as f64;
    // each car's brake capacity under the race's settings (the tire and transfer models it brakes on)
    let mut params = params;
    for p in params.iter_mut() {
        // the physical yaw inertia
        if m.globals.yaw_inertia_physical {
            p.yaw_inertia = p.physical_yaw_inertia(m.globals.dynamic_index);
        }
        let share = m.globals.yaw_inertia_gt3;
        if share > 0.0 {
            p.yaw_inertia += share * (params::GT3_YAW_PER_KG * p.mass - p.yaw_inertia);
        }
        let s = p.brake_sizing(&m.globals);
        for a in 0..2 {
            p.tires[a].brake_capacity = s.capacity[a];
        }
    }
    m.poses = cars
        .iter()
        .map(|c| {
            [Pose {
                pos: c.pos,
                heading: c.heading,
            }; 2]
        })
        .collect();
    m.params = params;
    m.cars = cars;
    m.rolling = rolling;
    m.walls = walls;
    m.written = written;
}
