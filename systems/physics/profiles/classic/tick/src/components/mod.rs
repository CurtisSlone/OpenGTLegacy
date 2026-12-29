//! Components: the data of the entities, one writer system each.
//!
//! Each doc comment names the **writer** (a [`crate::schedule::System`]), the stages it writes in, and the GT2
//! fields it replaces, with the SYSTEM-DATA-MAP data group (`CAR.BODY` etc.). The GT2 offsets are citations for the
//! adapter and the fixtures, not layout: nothing here mirrors the car record.
//!
//! * [`spec`]: the car's constants for this drive (CAR.CONST), built at race start.
//! * [`car`]: identity, controls, time step, drivetrain, body, contacts, ground (CAR.ID, CAR.CTRL, CAR.EFF,
//!   CAR.STEP, CAR.PT, CAR.BODY, CAR.CONTACT).
//! * [`wheel`]: the four wheels' state, split by writer (WHEEL).
//! * [`race`]: progress, race state, AI (CAR.RACE, CAR.AI).
//! * [`presentation`]: what the tick writes for the camera, renderer, sound and HUD (CAR.RENDER, CAR.SOUND,
//!   CAR.HUD).
//! * [`effects`]: smoke puffs (SMOKE.POOL).

pub mod car;
pub mod effects;
pub mod presentation;
pub mod race;
pub mod spec;
pub mod wheel;
