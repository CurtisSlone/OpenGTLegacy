//! Measurement only (camfeel branch): `GTL_CAMLOG=FILE` writes, per tick of a `--replay`, the player car and the chase
//! camera as the tick left them, and the blended camera and car at alpha 0.25, 0.5 and 0.75 between the tick before
//! and this one (the drawing's blend, `Shots::race_at`). Changes nothing in the game.
//!
//! Line: `t TICK kmh steer_fl car_x car_y car_z heading | a ALPHA eye_x eye_y eye_z back_x back_y back_z cx cy cz
//! fov_y x_scale shift_x shift_y ...` where (cx, cy, cz) is the drawn car's place in the camera's frame (right, up,
//! back), meters.

use std::io::Write;

use crate::Game;
use crate::snapshot::Shots;

pub struct CamLog {
    out: std::io::BufWriter<std::fs::File>,
}

impl CamLog {
    /// From `GTL_CAMLOG` (None: not asked for).
    pub fn from_env() -> Option<CamLog> {
        let p = std::env::var_os("GTL_CAMLOG")?;
        std::fs::File::create(&p).ok().map(|f| CamLog {
            out: std::io::BufWriter::new(f),
        })
    }

    /// One tick's line (nothing outside a race).
    pub fn tick(&mut self, g: &Game, shots: &Shots) {
        let Some(s) = g.race.as_ref() else { return };
        use physics::PhysicsModel;
        let cars = s.model.cars();
        let Some(c) = cars.first() else { return };
        let mut line = format!(
            "t {} {:.3} {:.6} {:.5} {:.5} {:.5} {:.6}",
            shots.cur.tick,
            c.speed * 3.6,
            c.wheels[0].steer,
            c.draw_position[0],
            c.draw_position[1],
            c.draw_position[2],
            c.heading
        );
        for a in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let Some(f) = shots.race_at(a) else { continue };
            let Some(v) = f.views[0].as_ref() else { continue };
            let Some(car) = v.cars.first() else { continue };
            line += &format!(" | a {a} {}", v.camera.log_words(car.pose.position));
        }
        let _ = writeln!(self.out, "{line}");
    }
}

/// Measurement only (HITCHLOG): `GTL_COURSELOG=FILE` writes, per race tick of a `--replay`, player 1's place on the
/// course (the snapshot's [`crate::snapshot::Progress`]): `t TICK route_m length_m lap sector sectors`, and a
/// `cross TICK WHAT` line when a lap or sector line was crossed in the tick. Changes nothing in the game.
pub struct CourseLog {
    out: std::io::BufWriter<std::fs::File>,
    last: Option<crate::snapshot::Progress>,
}

impl CourseLog {
    /// From `GTL_COURSELOG` (None: not asked for).
    pub fn from_env() -> Option<CourseLog> {
        let p = std::env::var_os("GTL_COURSELOG")?;
        std::fs::File::create(&p).ok().map(|f| CourseLog {
            out: std::io::BufWriter::new(f),
            last: None,
        })
    }

    /// One tick's line (nothing outside a race).
    pub fn tick(&mut self, s: &crate::Snapshot) {
        let Some(r) = s.race.as_ref() else {
            self.last = None;
            return;
        };
        let p = r.progress;
        if let Some(what) = self.last.as_ref().and_then(|b| p.crossed(b)) {
            let _ = writeln!(self.out, "cross {} {what}", s.tick);
        }
        self.last = Some(p);
        let _ = writeln!(
            self.out,
            "t {} {:.3} {:.3} {} {} {}",
            s.tick, p.route_m, p.length_m, p.lap, p.sector, p.sectors
        );
    }
}

/// Measurement only (SQUEALCHECK): `GTL_SOUNDLOG=FILE` writes, per race tick of a `--replay`, player 1's sound
/// inputs next to the slip they come from. Changes nothing in the game.
///
/// Line: `t TICK mph squeal | w SURFACE SQUEAL_BYTE SLIP_RATIO PATCH_LAT PATCH_LONG` for the four wheels (FL, FR,
/// RL, RR): the snapshot's squeal level (0..16384, `SoundShot.squeal`), and per wheel its surface (0 tarmac), its
/// squeal volume byte (wheel+0x1D), the slip ratio (Q12) and the contact patch's lateral and longitudinal speed (raw
/// classic units; the squeal bytes use the tick before's), then `| e RPM MIX_LOAD MIX_THROTTLE THROTTLE GEAR CLUTCH`:
/// the tach's rpm, the engine mix bytes (car+0x783 / +0x784, 0..128), the boosted throttle (car+0x64A, Q12), the
/// gear and the clutch phase (IDLESOUND), then `| s SIDE ALONG RATIO`
/// for each wheel: how it slides, m/s, and its slip ratio (0 0 0: not on the tarmac), `| b WHINE BOOST`,
/// `| h HITS CAR IMPACT PUSH` (the hits heard so far and the last one: against a car or not, how hard, N s) and `| v SPEED
/// DRAFT TO_GO` (m/s, the slipstream, the steps of 1/60 s to the start).
pub struct SoundLog {
    out: std::io::BufWriter<std::fs::File>,
}

impl SoundLog {
    /// From `GTL_SOUNDLOG` (None: not asked for).
    pub fn from_env() -> Option<SoundLog> {
        let p = std::env::var_os("GTL_SOUNDLOG")?;
        std::fs::File::create(&p).ok().map(|f| SoundLog {
            out: std::io::BufWriter::new(f),
        })
    }

    /// One tick's line (nothing outside a race).
    pub fn tick(&mut self, g: &Game) {
        let (Some(s), Some(r)) = (g.race.as_ref(), g.snapshot().race.as_ref()) else {
            return;
        };
        let c = &s.model.world().cars;
        let (Some(au), Some(gr), Some(ti), Some(su), Some(bo), Some(pt)) = (
            c.audio_inputs.rows.first(),
            c.wheel_ground.rows.first(),
            c.tires.rows.first(),
            c.suspension.rows.first(),
            c.body.rows.first(),
            c.powertrain.rows.first(),
        ) else {
            return;
        };
        let mut line = format!(
            "t {} {:.1} {}",
            g.snapshot().tick,
            f64::from(bo.speedometer.0) / 100.0,
            r.sound.squeal
        );
        for w in 0..4 {
            line.push_str(&format!(
                " | {} {} {} {} {}",
                gr.surface.0[w].0,
                au.squeal.0[w][0],
                ti.slip_ratio.0[w].0,
                su.patch_velocity_lat.0[w].0,
                su.patch_velocity_long.0[w].0
            ));
        }
        line.push_str(&format!(
            " | e {} {} {} {} {} {:?}",
            pt.rpm.0, au.mix_load, au.mix_throttle, pt.throttle_effective.0, pt.gear, pt.clutch
        ));
        for s in r.sound.slides.map(|s| if s.on { s } else { Default::default() }) {
            line.push_str(&format!(" | s {:.2} {:.2} {:.3}", s.side, s.along, s.ratio));
        }
        line.push_str(&format!(" | b {} {}", r.sound.turbo, r.sound.boost));
        let h = r.sound.hit;
        line.push_str(&format!(" | h {} {} {} {:.0}", h.count, u8::from(h.car), h.impact, h.push));
        line.push_str(&format!(" | v {:.1} {:.2} {}", r.sound.speed, r.sound.draft, r.to_go));
        let _ = writeln!(self.out, "{line}");
    }
}

/// Measurement only (SINK): `GTL_SINKLOG=FILE` writes, per race tick of a `--replay` and car, how far each drawn wheel's
/// lowest point is over the road (meters, along the vertical; negative: in the road). Changes nothing in the game.
///
/// Line: `t TICK CAR mph | place_y stroke plane road` for the wheels FL, FR, RL, RR: the wheel center in the car's
/// frame, its stroke, and the clearance to the car's own ground plane and to the course record's road (`-`: none near).
pub struct SinkLog {
    out: std::io::BufWriter<std::fs::File>,
    guide: Option<(String, Option<draw::CourseGuide>)>,
}

impl SinkLog {
    /// From `GTL_SINKLOG` (None: not asked for).
    pub fn from_env() -> Option<SinkLog> {
        let p = std::env::var_os("GTL_SINKLOG")?;
        std::fs::File::create(&p).ok().map(|f| SinkLog { out: std::io::BufWriter::new(f), guide: None })
    }

    /// One tick's lines (nothing outside a race).
    pub fn tick(&mut self, g: &Game) {
        let Some(s) = g.race.as_ref() else { return };
        use physics::PhysicsModel;
        let c = &s.draw;
        if self.guide.as_ref().is_none_or(|(id, _)| *id != c.course_id) {
            let guide = ovol::io::Ovol::shared(&c.course_root)
                .ok()
                .and_then(|o| draw::CourseGuide::from_course(&o, &c.course_id).ok());
            self.guide = Some((c.course_id.clone(), guide));
        }
        let guide = self.guide.as_ref().and_then(|(_, g)| g.as_ref());
        let (scale, move_m) = c.frame.map_or((1.0, [0.0; 3]), |f| {
            (f64::from(f[0][0]), core::array::from_fn(|a| f64::from(f[3][a])))
        });
        for (n, car) in s.model.cars().iter().enumerate() {
            let r = &car.draw_rotation;
            let at = |v: [f64; 3]| -> [f64; 3] {
                core::array::from_fn(|a| car.draw_position[a] + (0..3).map(|j| r[a][j] * v[j]).sum::<f64>())
            };
            let mut line = format!("t {} {n} {:.1}", g.snapshot().tick, car.speed * 2.236_936);
            for (k, w) in car.wheels.iter().enumerate() {
                let center = at(w.place);
                let radius = car.look.tires[k / 2].radius;
                let (gr, gp) = (&car.look.shadow_rotation, car.look.shadow_position);
                let up = [gr[0][1], gr[1][1], gr[2][1]];
                let d: f64 = (0..3).map(|a| (center[a] - gp[a]) * up[a]).sum::<f64>() - radius;
                let rec: [f64; 3] = core::array::from_fn(|a| (center[a] - move_m[a]) / scale);
                let road = guide.and_then(|g| {
                    let h = |x: f64, z: f64| g.height_near(x as f32, z as f32, Some(rec[1] as f32)).map(f64::from);
                    let y = h(rec[0], rec[2])?;
                    let slope = [h(rec[0] + 0.1, rec[2])? - y, h(rec[0], rec[2] + 0.1)? - y].map(|v| v / 0.1);
                    let cos = 1.0 / (1.0 + slope[0] * slope[0] + slope[1] * slope[1]).sqrt();
                    Some((rec[1] - y) * scale * cos - radius)
                });
                line += &format!(" | {:.4} {:.4} {d:.4} ", w.place[1], w.stroke);
                line += &road.map_or("-".to_string(), |v| format!("{v:.4}"));
                line += &format!(" @ {:.2} {:.3} {:.2}", rec[0], rec[1] - radius / scale, rec[2]);
            }
            let _ = writeln!(self.out, "{line}");
        }
    }
}
