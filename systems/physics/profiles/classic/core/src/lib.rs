//! classic-core: the classic mode's base. GT2's integer arithmetic, random numbers and quantities, with no GT2
//! memory and no game state.
//!
//! * [`math`]: GT2's integer math helpers (multipliers, shifted divide, square root, angle wrap, lengths) with
//!   their exact rounding, wrap and divide-by-zero results.
//! * [`rng`]: GT2's random numbers: the generator and one typed function per draw site.
//! * [`units`]: the classic quantities (GT2's integers with their units), their SI forms, and the
//!   [`units::UnitSystem`] a classic component is generic over.
//!
//! Depends only on `engine-storage`, whose `keep` format the quantities and the generator are saved in.
//!
//! # Who uses it
//!
//! The classic profile (`profile-classic`, `cardb`, `profile-classic-model`) uses all of it. These crates outside
//! the classic profile also do. Each is a known edge:
//!
//! * `race`: `units` (clock units, race times, fields, course distance, mph) and `rng` (the opponent pick). The
//!   race flow is GT2's and counts in GT2's integers.
//! * `course`: `units` (`CourseDistanceQ`, `PhysLen`, `Vec3`) and `math::divdi3`, for GT2's integer course and
//!   its height and section lookups.
//! * `modern-core`: `units` (`Classic` and the integers of the car spec and of the shared car state), and `math`
//!   in one test. It reads GT2's car spec and writes the state other systems read in GT2's units.
//! * `amateur`, `professional`, `master`, `modern-host`, `profiles`: `units::Classic`, to name the classic
//!   world type they are built over.
//! * `physics`: `units` (`Classic`, distances, `Quantity`). The saved race, the grid and the outputs read the
//!   classic world.
//! * `computer-driver`: `units` (`Classic`, distances, angles, pedals). The game's own driver reads the classic
//!   world and gives GT2's driver command.
//! * `game`: `units` (`Classic`, `Quantity`, `CourseLen`, `Vec3`, `CourseDistanceQ`, `RaceTimeMs`, the tick
//!   rate). It holds the classic world, reads its values in SI, and times ghosts in race ticks.
//! * `career` (tests only): `rng::ClassicRng`, GT2's prize car draw in the test against GT2's events.
//! * `mixed-cars` (a tool): `units` and `math::angle_diff`. It measures cars on the classic world.

pub mod math;
pub mod rng;
pub mod units;
