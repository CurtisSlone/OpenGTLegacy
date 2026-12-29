//! A tape: what a race's world held, tick by tick, as text. It keeps what the camera reads (the course's length, the
//! cars' sizes, each tick's clock, car poses, progress and places, each view's controls) and what the camera wrote
//! (each view's shot and mirror), so a camera can be run again on the inputs alone and its shots checked against
//! the ones kept. The wheels and the look are not kept.
//!
//! Numbers are written so they read back exactly. The format, one record a line, words split by spaces:
//!
//! ```text
//! tape 1
//! track LENGTH
//! body CAR RADIUS HALF_WIDTH
//! tick TICK DT PHASE PAUSED HOLD_LEFT HOLD
//! car CAR X Y Z R00 R01 R02 R10 R11 R12 R20 R21 R22 LAP DISTANCE SECTION PLACE
//! view VIEW VIEW_CHANGE LOOK_BACK CAMERA_MODE CAR_AHEAD CAR_BEHIND
//! shot VIEW X Y Z A00 .. A22 FOV_Y SHIFT_X SHIFT_Y X_SCALE LOD_ZOOM KIND TARGET CUT
//! mirror VIEW (as shot)
//! ```
//!
//! `body` lines follow `track`, one per car. Each `tick` line starts a frame; its `car` and `view` lines follow, one
//! per row in order, each view's `shot` and `mirror` (when it has them) after its `view` line. A section of `-` is
//! none; flags are `0` or `1`; a kind is `chase:N`, `onboard:N`, `course:N`, `flyby` or `free`. Lines starting `#`
//! are comments.

use std::fmt::Write as _;

use crate::components::{Body, Clock, Controls, M3, Motion, Phase, Progress, Shot, ShotKind, Standing, Track, V3};
use crate::world::RaceWorld;

/// A whole recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tape {
    pub track: Track,
    /// One per car.
    pub bodies: Vec<Body>,
    pub frames: Vec<Frame>,
}

/// One tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub clock: Clock,
    pub cars: Vec<CarRow>,
    pub views: Vec<ViewRow>,
}

/// One car at one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarRow {
    pub position: V3,
    pub rotation: M3,
    pub progress: Progress,
    pub standing: Standing,
}

/// One view at one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewRow {
    pub controls: Controls,
    pub shot: Option<Shot>,
    pub mirror: Option<Shot>,
}

/// Why a tape did not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapeError {
    /// From 1.
    pub line: usize,
    pub what: String,
}

impl std::fmt::Display for TapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "tape line {}: {}", self.line, self.what)
    }
}

impl std::error::Error for TapeError {}

impl Tape {
    /// A tape with no frames yet, from the world's course and car rows.
    pub fn begin(world: &RaceWorld) -> Tape {
        Tape {
            track: world.course.track,
            bodies: world.vehicle.body.rows.clone(),
            frames: Vec::new(),
        }
    }

    /// Add the world as it is now.
    pub fn push(&mut self, world: &RaceWorld) {
        self.frames.push(Frame::of(world));
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("tape 1\n");
        // (writing to a String does not fail)
        let _ = writeln!(s, "track {:?}", self.track.length_m);
        for (k, b) in self.bodies.iter().enumerate() {
            let _ = writeln!(s, "body {k} {:?} {:?}", b.radius_m, b.half_width_m);
        }
        for f in &self.frames {
            f.write(&mut s);
        }
        s
    }

    pub fn parse(text: &str) -> Result<Tape, TapeError> {
        let mut tape = Tape::default();
        let mut seen_head = false;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut w = Words::new(line, n + 1);
            let tag = w.word()?;
            if !seen_head {
                if tag != "tape" || w.word()? != "1" {
                    return Err(w.error("not a tape (the first line is `tape 1`)"));
                }
                seen_head = true;
                continue;
            }
            match tag {
                "track" => tape.track.length_m = w.real()?,
                "body" => {
                    w.row(tape.bodies.len())?;
                    tape.bodies.push(Body {
                        radius_m: w.real()?,
                        half_width_m: w.real()?,
                    });
                }
                "tick" => tape.frames.push(Frame {
                    clock: Clock {
                        tick: w.number()?,
                        dt_s: w.real()?,
                        phase: phase(&mut w)?,
                        paused: w.flag()?,
                        hold_left_s: w.real()?,
                        hold_s: w.real()?,
                    },
                    ..Frame::default()
                }),
                "car" => {
                    let f = w.frame(&mut tape.frames)?;
                    w.row(f.cars.len())?;
                    f.cars.push(CarRow {
                        position: w.v3()?,
                        rotation: w.m3()?,
                        progress: Progress {
                            lap: w.number()?,
                            distance_m: w.real()?,
                            section: match w.word()? {
                                "-" => None,
                                s => Some(s.parse().map_err(|_| w.error("a section"))?),
                            },
                        },
                        standing: Standing { place: w.number()? },
                    });
                }
                "view" => {
                    let f = w.frame(&mut tape.frames)?;
                    w.row(f.views.len())?;
                    f.views.push(ViewRow {
                        controls: Controls {
                            view_change: w.flag()?,
                            look_back: w.flag()?,
                            camera_mode: w.flag()?,
                            car_ahead: w.flag()?,
                            car_behind: w.flag()?,
                        },
                        ..ViewRow::default()
                    });
                }
                "shot" | "mirror" => {
                    let f = w.frame(&mut tape.frames)?;
                    let k = w.number::<usize>()?;
                    if k + 1 != f.views.len() {
                        return Err(w.error("a shot belongs after its view's line"));
                    }
                    let s = shot(&mut w)?;
                    let v = &mut f.views[k];
                    if tag == "shot" {
                        v.shot = Some(s)
                    } else {
                        v.mirror = Some(s)
                    }
                }
                _ => return Err(w.error(&format!("unknown record `{tag}`"))),
            }
            w.end()?;
        }
        if !seen_head {
            return Err(TapeError {
                line: 1,
                what: "an empty tape".into(),
            });
        }
        Ok(tape)
    }
}

impl Frame {
    /// The world as it is now.
    pub fn of(world: &RaceWorld) -> Frame {
        let p = &world.physics;
        Frame {
            clock: world.game.clock,
            cars: (0..world.car_count())
                .map(|k| CarRow {
                    position: p.motion.rows[k].position,
                    rotation: p.motion.rows[k].rotation,
                    progress: p.progress.rows[k],
                    standing: world.race.standing.rows[k],
                })
                .collect(),
            views: (0..world.view_count())
                .map(|v| ViewRow {
                    controls: world.input.controls.rows[v],
                    shot: world.camera.shot.rows[v],
                    mirror: world.camera.mirror.rows[v],
                })
                .collect(),
        }
    }

    /// Put the frame's inputs (clock, car poses, progress, places, controls) into `world`, as their writers would
    /// have; the shots are left as they are. The wheels are left too. False when the world's rows differ.
    pub fn load(&self, world: &mut RaceWorld) -> bool {
        if self.cars.len() != world.car_count() || self.views.len() != world.view_count() {
            return false;
        }
        world.game.clock = self.clock;
        for (k, c) in self.cars.iter().enumerate() {
            let m: &mut Motion = &mut world.physics.motion.rows[k];
            m.position = c.position;
            m.rotation = c.rotation;
            world.physics.progress.rows[k] = c.progress;
            world.race.standing.rows[k] = c.standing;
        }
        for (v, r) in self.views.iter().enumerate() {
            world.input.controls.rows[v] = r.controls;
        }
        true
    }

    fn write(&self, s: &mut String) {
        let c = &self.clock;
        let phase = match c.phase {
            Phase::Hold => "hold",
            Phase::Running => "running",
            Phase::Finished => "finished",
        };
        let _ = writeln!(
            s,
            "tick {} {:?} {phase} {} {:?} {:?}",
            c.tick,
            c.dt_s,
            u8::from(c.paused),
            c.hold_left_s,
            c.hold_s
        );
        for (k, r) in self.cars.iter().enumerate() {
            let section = r.progress.section.map_or("-".to_string(), |x| x.to_string());
            let _ = writeln!(
                s,
                "car {k} {} {} {} {:?} {section} {}",
                v3(&r.position),
                m3(&r.rotation),
                r.progress.lap,
                r.progress.distance_m,
                r.standing.place
            );
        }
        for (k, v) in self.views.iter().enumerate() {
            let c = &v.controls;
            let _ = writeln!(
                s,
                "view {k} {} {} {} {} {}",
                u8::from(c.view_change),
                u8::from(c.look_back),
                u8::from(c.camera_mode),
                u8::from(c.car_ahead),
                u8::from(c.car_behind)
            );
            for (tag, shot) in [("shot", &v.shot), ("mirror", &v.mirror)] {
                if let Some(x) = shot {
                    let kind = match x.kind {
                        ShotKind::Chase(n) => format!("chase:{n}"),
                        ShotKind::OnBoard(n) => format!("onboard:{n}"),
                        ShotKind::Course(n) => format!("course:{n}"),
                        ShotKind::FlyBy => "flyby".into(),
                        ShotKind::Free => "free".into(),
                    };
                    let _ = writeln!(
                        s,
                        "{tag} {k} {} {} {:?} {:?} {:?} {:?} {:?} {kind} {} {}",
                        v3(&x.eye),
                        m3(&x.axes),
                        x.fov_y,
                        x.shift[0],
                        x.shift[1],
                        x.x_scale,
                        x.lod_zoom,
                        x.target,
                        u8::from(x.cut)
                    );
                }
            }
        }
    }
}

fn v3(v: &V3) -> String {
    format!("{:?} {:?} {:?}", v[0], v[1], v[2])
}

fn m3(m: &M3) -> String {
    m.iter().map(v3).collect::<Vec<_>>().join(" ")
}

fn phase(w: &mut Words) -> Result<Phase, TapeError> {
    match w.word()? {
        "hold" => Ok(Phase::Hold),
        "running" => Ok(Phase::Running),
        "finished" => Ok(Phase::Finished),
        _ => Err(w.error("a phase (hold, running or finished)")),
    }
}

fn shot(w: &mut Words) -> Result<Shot, TapeError> {
    let eye = w.v3()?;
    let axes = w.m3()?;
    let fov_y = w.real()?;
    let shift = [w.real()?, w.real()?];
    let x_scale = w.real()?;
    let lod_zoom = w.real()?;
    let word = w.word()?;
    let (name, n) = word.split_once(':').unwrap_or((word, ""));
    let number = |w: &Words| n.parse::<u16>().map_err(|_| w.error("a kind's number"));
    let kind = match name {
        "chase" => ShotKind::Chase(n.parse().map_err(|_| w.error("a chase view's number"))?),
        "onboard" => ShotKind::OnBoard(number(w)?),
        "course" => ShotKind::Course(number(w)?),
        "flyby" => ShotKind::FlyBy,
        "free" => ShotKind::Free,
        _ => return Err(w.error(&format!("unknown shot kind `{word}`"))),
    };
    Ok(Shot {
        eye,
        axes,
        fov_y,
        shift,
        x_scale,
        lod_zoom,
        kind,
        target: w.number()?,
        cut: w.flag()?,
    })
}

/// One line's words.
struct Words<'a> {
    words: std::str::SplitWhitespace<'a>,
    line: usize,
}

impl<'a> Words<'a> {
    fn new(text: &'a str, line: usize) -> Words<'a> {
        Words {
            words: text.split_whitespace(),
            line,
        }
    }

    fn error(&self, what: &str) -> TapeError {
        TapeError {
            line: self.line,
            what: what.into(),
        }
    }

    fn word(&mut self) -> Result<&'a str, TapeError> {
        self.words.next().ok_or_else(|| self.error("the line ends early"))
    }

    fn end(&mut self) -> Result<(), TapeError> {
        match self.words.next() {
            None => Ok(()),
            Some(x) => Err(self.error(&format!("`{x}` past the line's end"))),
        }
    }

    fn real(&mut self) -> Result<f64, TapeError> {
        let x = self.word()?;
        x.parse().map_err(|_| self.error(&format!("`{x}` is not a number")))
    }

    fn number<T: std::str::FromStr>(&mut self) -> Result<T, TapeError> {
        let x = self.word()?;
        x.parse()
            .map_err(|_| self.error(&format!("`{x}` is not a whole number in range")))
    }

    fn flag(&mut self) -> Result<bool, TapeError> {
        match self.word()? {
            "0" => Ok(false),
            "1" => Ok(true),
            x => Err(self.error(&format!("`{x}` is not 0 or 1"))),
        }
    }

    fn v3(&mut self) -> Result<V3, TapeError> {
        Ok([self.real()?, self.real()?, self.real()?])
    }

    fn m3(&mut self) -> Result<M3, TapeError> {
        Ok([self.v3()?, self.v3()?, self.v3()?])
    }

    /// The row number next: it must be `want`.
    fn row(&mut self, want: usize) -> Result<(), TapeError> {
        let k = self.number::<usize>()?;
        if k == want {
            Ok(())
        } else {
            Err(self.error(&format!("row {k} where row {want} belongs")))
        }
    }

    /// The frame a `car`, `view` or shot line belongs to.
    fn frame<'f>(&self, frames: &'f mut [Frame]) -> Result<&'f mut Frame, TapeError> {
        frames
            .last_mut()
            .ok_or_else(|| self.error("a row before the first `tick` line"))
    }
}

#[cfg(test)]
mod tests;
