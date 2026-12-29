//! The replay director: which camera is live each tick, and when the picture cuts (GT2's `800109FC` and
//! `80011704`). It reads the cars' poses and the
//! course's camera rows and keeps only the viewer's choices and the chase cameras' lag springs: nothing of the
//! race depends on it, so a replay can be watched with any choices and seek freely.
//!
//! Two modes, toggled by one button (GT2: Circle): the course's TV cameras, and the views from the watched car,
//! stepped by a second button (GT2: Square): in-car, chase near, chase far, overhead, then the rear and side
//! mounts. Two more buttons step the watched car by race position (GT2: Up and Down). With no TV row for the
//! car's place (a gap in the table, or a course with none) the TV mode shows the fallback car view.

use crate::math;
use crate::rows::{CourseCameras, Shot};
use crate::shots::{self, ChaseOffset, Lag, LagGains, Mounts, Subject, View};

/// The viewer's mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Tv,
    Car,
}

/// A view from the watched car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarView {
    /// A mount of the mount table.
    Mount(u8),
    #[default]
    ChaseNear,
    ChaseFar,
}

/// The car views the second button steps through, in GT2's order: in-car (mount 0), chase near, chase far,
/// overhead (mount 12), then mounts 7 to 11 (in-car backwards, the two sides forward, the two sides back).
pub const CAR_VIEWS: [CarView; 9] = [
    CarView::Mount(0),
    CarView::ChaseNear,
    CarView::ChaseFar,
    CarView::Mount(12),
    CarView::Mount(7),
    CarView::Mount(8),
    CarView::Mount(9),
    CarView::Mount(10),
    CarView::Mount(11),
];

/// The replay buttons pressed this tick (edges, not holds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    /// TV cameras / car views.
    pub mode: bool,
    /// The next car view.
    pub view: bool,
    /// Watch the car one place ahead / behind (wrapping).
    pub car_ahead: bool,
    pub car_behind: bool,
}

/// What does not change during a replay.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub mounts: Mounts,
    /// Chase near and far.
    pub chase: [ChaseOffset; 2],
    pub lag: LagGains,
    /// The zoom of the car views (GT2: the player's field-of-view option, H 216 by default: 1.35).
    pub car_focal: f64,
    /// The car view shown when the TV mode has no camera for the car's place.
    pub fallback: CarView,
    /// The tick length, seconds (the lag springs' step).
    pub dt: f64,
}

/// Everything one step reads.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub cameras: Option<&'a CourseCameras>,
    /// The route's length, meters (the rows' distances wrap at it).
    pub length_m: f64,
    pub cars: &'a [Subject],
    pub buttons: Buttons,
}

/// Which camera made the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A course camera row.
    Row(usize),
    /// A car view.
    Car(CarView),
}

/// One tick's camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub view: View,
    pub source: Source,
    /// The car watched.
    pub target: usize,
    /// The view is from inside the watched car.
    pub inside: bool,
    /// The picture is not to be blended with the tick before: another camera, another car, the first tick, a
    /// seek.
    pub cut: bool,
}

/// The director's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Director {
    pub mode: Mode,
    /// Index into [`CAR_VIEWS`].
    pub car_view: u8,
    /// The car watched.
    pub target: usize,
    lags: Vec<Lag>,
    last: Option<(Mode, Source, usize)>,
    held: Option<View>,
}

impl Director {
    /// A director watching `target`, in the TV mode.
    pub fn new(target: usize) -> Director {
        Director { target, ..Director::default() }
    }

    /// Forget the motion so far: the next picture is a cut and the chase cameras sit settled behind their cars (a
    /// seek, a restart). The viewer's choices stay.
    pub fn reset(&mut self) {
        self.lags.clear();
        self.last = None;
        self.held = None;
    }

    /// A car's chase camera lag as the last step left it (None before the first step, or no such car).
    pub fn lag(&self, car: usize) -> Option<&Lag> {
        self.lags.get(car)
    }

    /// The car at race position `place` (the first car when none is there).
    fn car_at(cars: &[Subject], place: i32) -> usize {
        cars.iter().position(|c| i32::from(c.place) == place).unwrap_or(0)
    }

    fn buttons(&mut self, f: &Frame) {
        let b = f.buttons;
        if b.mode {
            self.mode = if self.mode == Mode::Tv { Mode::Car } else { Mode::Tv };
        }
        let n = f.cars.len() as i32;
        let place = f.cars.get(self.target).map_or(0, |c| i32::from(c.place));
        // GT2 takes a step only when one of the two is pressed
        let next = match (b.car_ahead, b.car_behind) {
            (true, false) => Some(if place - 1 != 0 { place - 1 } else { n }),
            (false, true) => Some(if n > place { place + 1 } else { 1 }),
            _ => None,
        };
        if let Some(p) = next {
            self.target = Director::car_at(f.cars, p);
        }
        if b.view {
            self.car_view = (self.car_view + 1) % CAR_VIEWS.len() as u8;
        }
    }

    fn car_view(&self, s: &Setup, car: &Subject, lag: &Lag, v: CarView) -> (View, bool) {
        match v {
            CarView::Mount(k) => match s.mounts.rows.get(usize::from(k)) {
                Some(m) => (shots::on_board(m, s.mounts.side_gap_m, car, s.car_focal), m.inside),
                // no such mount in this race's table: the near chase camera
                None => (shots::chase(s.chase[0], car, lag.yaw_lag, lag.pitch_lag, s.car_focal), false),
            },
            CarView::ChaseNear => (shots::chase(s.chase[0], car, lag.yaw_lag, lag.pitch_lag, s.car_focal), false),
            CarView::ChaseFar => (shots::chase(s.chase[1], car, lag.yaw_lag, lag.pitch_lag, s.car_focal), false),
        }
    }

    /// One tick: the buttons, the lag springs, then the live camera. None when there is no car.
    pub fn step(&mut self, s: &Setup, f: &Frame) -> Option<Picture> {
        if f.cars.is_empty() {
            return None;
        }
        self.buttons(f);
        if self.target >= f.cars.len() {
            self.target = 0;
        }
        // every car's spring runs every tick, so a change of car finds its camera where it would have been
        if self.lags.len() != f.cars.len() {
            self.lags = f.cars.iter().map(|c| math::yaw_pitch(&c.axes)).map(|(y, p)| Lag::settled(y, p)).collect();
        } else {
            for (lag, c) in self.lags.iter_mut().zip(f.cars) {
                let (y, p) = math::yaw_pitch(&c.axes);
                lag.step(&s.lag, y, p, s.dt);
            }
        }
        let car = &f.cars[self.target];
        let lag = self.lags[self.target];
        let row = match self.mode {
            Mode::Tv => f.cameras.and_then(|t| t.select(car.lap, car.distance_m, f.length_m).map(|i| (i, &t.rows[i]))),
            Mode::Car => None,
        };
        let (view, source, inside) = match row {
            Some((i, r)) => {
                let u = r.progress(car.distance_m, f.length_m);
                let (view, inside) = match &r.shot {
                    Shot::Follow { focal, path } => (shots::follow(*focal, path, u, car.position), false),
                    Shot::Fixed { eye, yaw, pitch, roll, focal } => (shots::fixed(*eye, *yaw, *pitch, *roll, *focal), false),
                    Shot::OnBoard { mount, focal } => match s.mounts.rows.get(usize::from(*mount)) {
                        Some(m) => (shots::on_board(m, s.mounts.side_gap_m, car, *focal), m.inside),
                        None => self.car_view(s, car, &lag, s.fallback),
                    },
                    Shot::Tracking { focal_max, focal_min, fill, path } => {
                        (shots::tracking(*focal_max, *focal_min, *fill, path, u, car.position, car.radius_m), false)
                    }
                    // the camera stays where the last picture left it
                    Shot::Hold => (self.held.unwrap_or_else(|| self.car_view(s, car, &lag, s.fallback).0), false),
                };
                (view, Source::Row(i), inside)
            }
            None => {
                let v = match self.mode {
                    Mode::Tv => s.fallback,
                    Mode::Car => CAR_VIEWS[usize::from(self.car_view) % CAR_VIEWS.len()],
                };
                let (view, inside) = self.car_view(s, car, &lag, v);
                (view, Source::Car(v), inside)
            }
        };
        // GT2 cuts on a change of mode too, even when the fallback view is the car view just shown
        let key = (self.mode, source, self.target);
        let cut = self.last != Some(key);
        self.last = Some(key);
        self.held = Some(view);
        Some(Picture { view, source, target: self.target, inside, cut })
    }
}

#[cfg(test)]
mod tests;
