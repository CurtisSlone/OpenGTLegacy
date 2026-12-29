//! The replay cameras: title-neutral, pure code in real units.
//!
//! * [`rows`]: a course's TV camera rows (the shape proposed for the OVol record), the choice of the live row by
//!   the watched car's lap and distance, and the camera paths.
//! * [`shots`]: the cameras: follow, fixed, tracking, the mounts on a car, the chase camera and its lag spring.
//! * [`director`]: the replay director: the viewer's buttons, which camera is live, the cuts.
//! * [`race`]: the race's player cameras on the race world (`race-state`): the player views, look back, the start's
//!   fly-by, the rear-view mirror, split screen and the lens.
//! * [`shot`]: a view's shot as the drawing takes it: its mode, its mirror, the blend between two ticks, the hood
//!   view, the car-look cameras and the camera log's words.
//! * [`generate`]: cameras made from a route, for a course that stores none.
//! * [`orbit`]: the cameras of the tools and the menus, outside a race: the orbit over a course or around a model,
//!   free flight, the menus' car view and its turntable spin, the start-grid camera.
//! * [`film`]: the camera that runs a course's line with no car on it (the CourseRunner's view and films).
//!
//! The rules are GT2's (its race overlay's camera code), which GT1
//! shares. The tests compare with GT2's integer camera's answers, kept as files beside the camera tapes
//! (`tests/made_up.rs` on made-up rows, `tests/course_cameras.rs` on every camera of GT2's disc, `tests/tapes.rs` on
//! races). Nothing here reads content, a title's format or the race: the game hands in the rows, the cars' poses,
//! the buttons and, for a floor, the course's height. The tool cameras answer a plain [`LookAt`] the caller hands
//! to its renderer.

pub mod director;
pub mod film;
pub mod generate;
pub mod math;
pub mod orbit;
pub mod race;
pub mod rows;
pub mod shot;
pub mod shots;

pub use director::{Buttons, CarView, Director, Frame, Mode, Picture, Setup, Source};
pub use orbit::{CarFraming, Fly, LookAt, Orbit, Spin};
pub use race::{Floor, FlyBy, Ground, Lens, Mirror, PlayerCamera, PlayerView, RaceCameras, RaceSetup, Travel};
pub use rows::{CameraRow, CourseCameras, Path, PathCubic, PathPoint, Shot};
pub use shot::{CameraMode, CameraShot, CarLook, HoodMount};
pub use shots::{ChaseOffset, Lag, LagGains, Mount, Mounts, Side, Subject, View};
