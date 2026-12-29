//! The CourseRunner's camera modes: overview (an orbit over the whole course, the map view looking straight down),
//! free fly, a camera run along the line, and the start grid. The cameras themselves are the camera system's
//! (`camera::orbit`, `camera::film`); this turns their answer into the renderer's camera.

use camera::LookAt;
use engine_render::Camera;

/// Which camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// An orbit around the course's center (drag to turn, wheel to zoom, right drag to move).
    Overview,
    /// Free flight (W A S D, Q / E down and up, drag to look).
    Fly,
    /// Along the racing line (or the longest AI line, or the route) at a set speed.
    RunLine,
    /// Behind the pole slot (or the first start point), looking down the grid.
    Grid,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Overview, Mode::Fly, Mode::RunLine, Mode::Grid];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Overview => "overview",
            Mode::Fly => "free fly",
            Mode::RunLine => "run the line",
            Mode::Grid => "start grid",
        }
    }

    /// From a command-line word.
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "overview" | "map" => Some(Mode::Overview),
            "fly" => Some(Mode::Fly),
            "run" | "line" => Some(Mode::RunLine),
            "grid" => Some(Mode::Grid),
            _ => None,
        }
    }
}

/// The renderer's camera for a camera system's answer (a centered lens, square pixels).
pub fn drawn(l: LookAt) -> Camera {
    Camera {
        eye: l.eye,
        target: l.target,
        up: l.up,
        fov_y: l.fov_y,
        near: l.near,
        center: [0.0, 0.0],
        x_scale: 1.0,
    }
}
