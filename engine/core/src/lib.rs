//! engine-core: what every game system stands on and that knows no title and no game.
//!
//! | Module | What |
//! |---|---|
//! | [`access`] | who writes and who reads each datum of a shared world ([`access::Plan`]), checked when the plan is built: one writer per datum, reads in the order they need |
//! | [`clock`] | [`Rate`] (ticks a second, given by the game at load), [`TickClock`] (game time = the tick count, moved only by the game) and [`Pacer`] (the display's time into ticks due and the fraction toward the next) |
//! | [`queue`] | [`Events`] with [`Observer`]s |
//! | [`entity`] | entity ids and component columns (struct of arrays) |
//! | [`par`] | work split over a few threads, done on the calling thread when no thread can start |
//! | [`splitmix`] | SplitMix64, a small generator for draws that are the same on every run |
//! | [`schedule`], [`run`] | a schedule's steps as data and the runner that walks them |
//! | [`units`] | power in watts and in hp, and a disc's stored PS read into them |

pub mod access;
pub mod clock;
pub mod entity;
pub mod par;
pub mod queue;
pub mod run;
pub mod schedule;
pub mod splitmix;
pub mod units;

pub use clock::{MAX_TICKS_PER_FRAME, Pacer, Rate, Span, TickClock};
pub use queue::{Events, Observer};
