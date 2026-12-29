//! The schedules as data: the classic tick T0..T16 (input + GT2's stages A..K), the
//! classic frame, the modern frame, the race-init steps with their random draws, and, for every stage, what it
//! writes (with the one writer system) and what it reads **and from when**: this tick, last tick (a read before
//! this tick's write: the lags of SYSTEM-DATA-MAP H4 / H5, made explicit), this frame, or the race's constants.
//!
//! The tests check the data against itself: the classic order is GT2's; every "last tick" read happens before every
//! writer of that data in the tick; every "this tick" read after a writer; each datum has one writer system; no
//! tick stage draws a random number.
//!

use crate::resources::RngStream;
use engine_core::schedule::Schedule;

/// How often a step runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cadence {
    /// One simulation step (classic: 30 Hz; modern: the chosen rate).
    Tick,
    /// One pass of the frame loop (classic: one tick per frame, two video fields; modern: one presented picture).
    Frame,
    /// One video field (classic: 60 Hz NTSC; GT2's sound flush runs here).
    Field,
    /// Once per drive, at race init.
    Race,
    /// Once per race session.
    Session,
    /// Only when an event fires.
    Event,
}

/// How a step walks the entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Iteration {
    /// One call, no entity loop.
    Once,
    /// One call per car, in car index order.
    PerCar,
    /// One call per car, in the running order (classic stage G).
    PerCarRunningOrder,
    /// One call that loops over every car itself (GT2's "all" calls: the loop order is part of the step).
    AllCars,
    /// One call per unordered car pair (n(n-1)/2), in a fixed pair order.
    PerPair,
    /// One call per AI-driven car.
    PerAiCar,
    /// One call per view.
    PerView,
}

/// The writer systems. One system writes a datum; a system may run in several stages (Dynamics in T1, T2, T6, T8,
/// T9, T11). Each will be one module (later one crate or a part of one).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum System {
    /// Race init: specs, tables, set-up, course.
    Setup,
    /// Pads, replay and ghost streams -> commands; the replay recorder.
    Input,
    /// Commands -> applied controls (player steering path, AI pass-through, wheel steer).
    Controls,
    /// AI driver (A6), race state and pit (G), rubber band (K).
    Ai,
    /// ABS, ASC, TCS (A8).
    Assists,
    /// Grip, wear, slip direction, slip ratio, tire forces (A4, A5, A7, A9).
    Tires,
    /// Engine torque lookup (A3), drivetrain (A9), rolling wheel step (F6).
    Drivetrain,
    /// Time step, aero, integration, collisions, suspension and pose, speeds, damage.
    Dynamics,
    /// Wheel probes and surfaces (C-E).
    RoadProbe,
    /// Smoke and sound emitter (F2), smoke spawn and aging.
    Effects,
    /// Progress and lap lines (G), clock (H), license checks, rank (J), hold, countdown, finish, pause.
    RaceFlow,
    /// Render pose (I).
    RenderTransform,
    /// Cameras per view (and the lag spring in modern).
    Camera,
    /// HUD timers and per-car HUD state.
    Hud,
    /// Car sounds, music, voice allocation.
    Sound,
    /// View set-up and the camera-distance order.
    ViewSetup,
    /// Picture output (renderer feed).
    Render,
    /// The session machine (outside the drive).
    Session,
}

/// What a stage writes or reads. Fine enough that each datum has one writer system and that the lags can be named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Data {
    // constants of the drive (race init)
    CarSpec,
    Entrant,
    RaceSetup,
    EventRules,
    Course,
    CourseTiming,
    SurfaceTables,
    PhysicsConstants,
    AiTable,
    RubberBandParams,
    // input and controls
    Pads,
    PlayerCommands,
    AiCommands,
    ReplayRecord,
    ControlInput,
    SteeringState,
    WheelSteer,
    /// The wall-hit misalignment (T9;split from `WheelSteer`).
    WheelDamage,
    EffectiveControl,
    /// The assists' understeer and slide measures (T7 -> T8).
    AssistMeasures,
    // time step
    CarDt,
    LastCarDt,
    TimeScale,
    // drivetrain
    EngineTorque,
    Powertrain,
    WheelSpin,
    // tires
    TireGrip,
    TireWear,
    SlipDirection,
    SlipRatio,
    TireForces,
    // body
    AeroForces,
    MoveVector,
    Motion,
    Position,
    Attitude,
    BodyBasis,
    GroundPlane,
    Speeds,
    WheelLoad,
    WheelOffsets,
    PatchVelocity,
    DamageClass,
    // contacts
    Contacts,
    /// The hit timer (car+0x76A): counted down at T1 (stage A's first loop), set at T9's hits; read by the sound
    /// (its own datum so T5's last-tick contacts stay a lag).
    HitTimer,
    Proximity,
    Draft,
    ContactHistory,
    // ground
    Ground,
    WheelGround,
    // presentation written in the tick
    AudioInputs,
    SmokeEmit,
    /// The body's dirt (T11 emitter).
    Dirt,
    /// The rumble levels (T11 emitter -> T14).
    Rumble,
    RenderPose,
    /// The players' pad rumble words (T14).
    PadRumble,
    // race
    CourseProgress,
    LapProgress,
    SectorBoards,
    HudMessage,
    CarRaceState,
    AiState,
    RaceClock,
    LicenceStatus,
    RunningOrder,
    /// The race result, points and the players' lap tables.
    RaceResult,
    // frame
    RaceHold,
    PauseState,
    Countdown,
    FinishSequence,
    DriveExit,
    SmokePool,
    Camera,
    HudCar,
    HudFrameCounter,
    CarVoices,
    DrawOrder,
    Projection,
    Picture,
    RngStreams,
}

/// When the value a stage reads was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    /// Written earlier in this tick (or earlier in this stage).
    ThisTick,
    /// Last tick's value: every writer of it in the tick runs at or after the reader (a read-before-write lag).
    PrevTick,
    /// Written by a frame step before the tick (pads, race hold).
    ThisFrame,
    /// A constant of the drive (written at race init).
    Race,
}

/// What can stop or change a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gate {
    /// Pause: no tick and no frame timer runs.
    Paused,
    /// The race hold skips the stage (H11: collisions; the clock).
    HoldSkips,
    /// The race hold freezes cars inside the stage (clutch out, AI grid hold, the suspension and wall tests; stage G
    /// keeps only the course distance, the lap lines and race state wait: START-DIST).
    HoldFreezes,
    /// Per-car paths chosen by the car's race state (H12: input path, assists, damage, course cut, suspension,
    /// gears).
    RaceState,
    /// Runs only in some race kinds (license checks: kind 3; rubber band: kinds 2, 4, 12, and kind 0's variant).
    Kinds(&'static [u8]),
}

/// The classic tick's stages. `T0` is the input; `T1..T16` are GT2's A..K (A3 and A4 share T3, as).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TickStage {
    T0Input,
    T1TimeStep,
    T2Aero,
    T3TorqueAndGrip,
    T4SlipDirection,
    T5Controls,
    T6SlipRatioDamage,
    T7Assists,
    T8ForcesDrivetrainIntegration,
    T9Collisions,
    T10RoadProbe,
    T11BodyPose,
    T12Progress,
    T13Clock,
    T14RenderTransform,
    T15Rank,
    T16RubberBand,
}

/// One stage of a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageSpec {
    pub stage: TickStage,
    /// GT2's stage label.
    pub gt2: &'static str,
    pub what: &'static str,
    pub iteration: Iteration,
    /// Sub-steps in order, when the stage has more than one writer or a lag inside it.
    pub steps: &'static [&'static str],
    pub writes: &'static [(Data, System)],
    pub reads: &'static [(Data, When)],
    pub gates: &'static [Gate],
}

use Data as D;
use Gate as G;
use System as S;
use When as W;

const NOT_PAUSED: &[Gate] = &[G::Paused];

/// The classic tick, GT2's order exactly.
pub static CLASSIC_TICK: &[StageSpec] = &[
    StageSpec {
        stage: TickStage::T0Input,
        gt2: "input",
        what: "each car's command for this tick from its source: the pad state latched by the frame, the replay or ghost stream; the replay recorder takes the player's (GT2 reads the stream inside A6: moved here, it depends on nothing A1..A5 write)",
        iteration: Iteration::PerCar,
        steps: &[],
        writes: &[(D::PlayerCommands, S::Input), (D::ReplayRecord, S::Input)],
        reads: &[(D::Pads, W::ThisFrame), (D::Entrant, W::Race)],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T1TimeStep,
        gt2: "A1",
        what: "car dt = tick dt x time scale (the rubber band of the previous tick); stage A's first loop counts the hit timer and the HUD message priority down (update 2026-11-01, VS-14)",
        iteration: Iteration::PerCar,
        steps: &[
            "Dynamics: hit timer - 1; RaceFlow: message priority - 1 (not 0, not 255)",
            "Dynamics: car dt",
        ],
        writes: &[
            (D::CarDt, S::Dynamics),
            (D::HitTimer, S::Dynamics),
            (D::HudMessage, S::RaceFlow),
        ],
        reads: &[(D::TimeScale, W::PrevTick)],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T2Aero,
        gt2: "A2",
        what: "the draft factor (built by last tick's slipstream input, decaying without it), drag with the slipstream, downforce per axle",
        iteration: Iteration::PerCar,
        steps: &[],
        // (8003DA54 also integrates the draft factor car+0x7A2: Dynamics writes Draft here
        // as well as at T9; it reads this tick's dt)
        writes: &[(D::AeroForces, S::Dynamics), (D::Draft, S::Dynamics)],
        reads: &[
            (D::Draft, W::PrevTick),
            (D::Speeds, W::PrevTick),
            (D::CarDt, W::ThisTick),
            (D::CarSpec, W::Race),
            (D::PhysicsConstants, W::Race),
        ],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T3TorqueAndGrip,
        gt2: "A3+A4",
        what: "engine torque at the previous engine speed and the curve lookups; tire grip (and wear) from previous-tick load, surface, roll",
        iteration: Iteration::AllCars,
        steps: &[
            "A3 Drivetrain: torque curve at last tick's engine speed, friction",
            "A4 Tires: grip = surface x camber x load curves; wear",
        ],
        writes: &[
            (D::EngineTorque, S::Drivetrain),
            (D::TireGrip, S::Tires),
            (D::TireWear, S::Tires),
        ],
        reads: &[
            (D::Powertrain, W::PrevTick),
            (D::WheelLoad, W::PrevTick),
            (D::WheelGround, W::PrevTick),
            (D::Attitude, W::PrevTick),
            (D::GroundPlane, W::PrevTick),
            // (the pit lane flag skips tire wear)
            (D::Ground, W::PrevTick),
            (D::CarSpec, W::Race),
            (D::EventRules, W::Race),
            (D::PhysicsConstants, W::Race),
        ],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T4SlipDirection,
        gt2: "A5",
        what: "contact-patch slip direction and low-speed fade, from the previous tick's patch velocity",
        iteration: Iteration::AllCars,
        steps: &[],
        writes: &[(D::SlipDirection, S::Tires)],
        reads: &[(D::PatchVelocity, W::PrevTick)],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T5Controls,
        gt2: "A6",
        what: "the AI driver makes its command (this tick's dt, slip directions and wear; last tick's everything else: H5); the controls stage applies every car's command (player steering path with last tick's speed and this tick's slip directions; AI as is)",
        iteration: Iteration::PerCar,
        steps: &[
            "Ai: driver -> AiCommands (AI cars, and the player's car when its race state is not racing)",
            "Controls: commands -> ControlInput, SteeringState, WheelSteer",
        ],
        // (the Ai system also writes CarRaceState here: the pit timer's countdown, which GT2
        // does in stage A's first loop (8003E070) and nothing reads before A6, and the finish stop's park, 80037684)
        // (the wheel yaw is not written here: GT2 computes it in A7 after every car's
        // controls, so `Controls` writes WheelSteer at T6)
        writes: &[
            (D::AiCommands, S::Ai),
            (D::AiState, S::Ai),
            (D::CarRaceState, S::Ai),
            (D::ControlInput, S::Controls),
            (D::SteeringState, S::Controls),
        ],
        reads: &[
            (D::PlayerCommands, W::ThisTick),
            (D::CarDt, W::ThisTick),
            (D::SlipDirection, W::ThisTick),
            (D::TireWear, W::ThisTick),
            (D::Motion, W::PrevTick),
            (D::Position, W::PrevTick),
            (D::Speeds, W::PrevTick),
            (D::CourseProgress, W::PrevTick),
            (D::LapProgress, W::PrevTick),
            (D::Contacts, W::PrevTick),
            (D::Proximity, W::PrevTick),
            (D::CarRaceState, W::PrevTick),
            (D::Powertrain, W::PrevTick),
            (D::RaceClock, W::PrevTick),
            (D::RaceHold, W::ThisFrame),
            (D::Ground, W::PrevTick),
            (D::ControlInput, W::PrevTick),
            (D::AiState, W::PrevTick),
            (D::AiTable, W::Race),
            (D::Course, W::Race),
            (D::CarSpec, W::Race),
        ],
        gates: &[G::Paused, G::HoldFreezes, G::RaceState],
    },
    StageSpec {
        stage: TickStage::T6SlipRatioDamage,
        gt2: "A7",
        what: "damage class and the wheel yaw (steering through Ackermann and toe, the wall-hit misalignment in damage class 2); slip ratio from the previous tick's spin speed and patch velocity with this tick's wheel yaw",
        iteration: Iteration::PerCar,
        steps: &[
            "per car: Dynamics: damage class (AI-controlled or not racing: none); Controls: wheel yaw",
            "per car: Tires: slip ratio, its side and sign (to T8)",
        ],
        // (WheelSteer is written here, GT2's A7 loop; the slip ratio's side and sign
        // live in TireState (SlipRatio) until T8)
        writes: &[
            (D::DamageClass, S::Dynamics),
            (D::WheelSteer, S::Controls),
            (D::SlipRatio, S::Tires),
        ],
        reads: &[
            (D::ControlInput, W::ThisTick),
            (D::WheelDamage, W::PrevTick),
            (D::WheelSpin, W::PrevTick),
            (D::PatchVelocity, W::PrevTick),
            (D::CarRaceState, W::ThisTick),
            (D::Entrant, W::Race),
            (D::CarSpec, W::Race),
            (D::PhysicsConstants, W::Race),
        ],
        gates: &[G::Paused, G::RaceState],
    },
    StageSpec {
        stage: TickStage::T7Assists,
        gt2: "A8",
        what: "the understeer and slide measures from last tick's motion and this tick's steering; TCS scales the engine throttle, the ASC single-wheel brake and ABS the brake demand (AI cars, and a player's car the AI drives, with the AI table's settings)",
        iteration: Iteration::PerCar,
        steps: &[
            "per car: the measures (8003E070's loop after the slip ratios)",
            "per car: TCS (8003DE14), ASC and ABS (8003DB94)",
        ],
        // (the measures are AssistMeasures, read again by T8's active differential)
        writes: &[(D::EffectiveControl, S::Assists), (D::AssistMeasures, S::Assists)],
        reads: &[
            (D::ControlInput, W::ThisTick),
            (D::SteeringState, W::ThisTick),
            (D::SlipRatio, W::ThisTick),
            (D::TireGrip, W::ThisTick),
            (D::EngineTorque, W::ThisTick),
            (D::Powertrain, W::PrevTick),
            (D::Speeds, W::PrevTick),
            (D::Motion, W::PrevTick),
            (D::WheelLoad, W::PrevTick),
            (D::CarRaceState, W::ThisTick),
            (D::Entrant, W::Race),
            (D::AiTable, W::Race),
            (D::CarSpec, W::Race),
            (D::PhysicsConstants, W::Race),
        ],
        gates: &[G::Paused, G::RaceState],
    },
    StageSpec {
        stage: TickStage::T8ForcesDrivetrainIntegration,
        gt2: "A9",
        what: "clutch phase, tire forces, the drivetrain (wheel torque, active diff, engine to axles, axle diffs and wheel spins), force sums -> speed, yaw, world velocity, gears, turbo; then the move vector",
        iteration: Iteration::AllCars,
        steps: &[
            "Drivetrain: the clutch phase (the engine throttle forced in the shift slip; a request that cannot launch cleared), brake torques, wheel flags",
            "Dynamics: force sums cleared, rolling resistance",
            "Tires: longitudinal and lateral forces (this tick's grip, slip ratio, slip direction, wheel yaw; last tick's spin, patch velocity, speed, load)",
            "Dynamics: forward force sum and speed (quirk: the brake sum reads wheel 0's lateral force for every wheel)",
            "Drivetrain: wheel torque, active diff (this tick's understeer measure), drive axles (last tick's lateral g), axle diffs",
            "Drivetrain: the gear step (engine speed by clutch phase, rpm, gear choice)",
            "Dynamics: yaw rate and lateral acceleration, world velocity (held / parked / rest clamp / integrate, contact impulse)",
            "Tires: wear accumulator; the retire check (low grip; an AI car's pit request goes out as an event, folded at T12)",
            "Dynamics: move vector",
        ],
        // (also TireWear (the accumulator, the low-grip flag) and Speeds (the forward speed
        // and the rest clamp); reads the assist measures, last tick's contacts (side push), body basis, ground and
        // wheel ground)
        writes: &[
            (D::TireForces, S::Tires),
            (D::TireWear, S::Tires),
            (D::Powertrain, S::Drivetrain),
            (D::WheelSpin, S::Drivetrain),
            (D::Motion, S::Dynamics),
            (D::Speeds, S::Dynamics),
            (D::MoveVector, S::Dynamics),
        ],
        reads: &[
            (D::AssistMeasures, W::ThisTick),
            (D::Contacts, W::PrevTick),
            (D::BodyBasis, W::PrevTick),
            (D::Ground, W::PrevTick),
            (D::WheelGround, W::PrevTick),
            (D::CarRaceState, W::ThisTick),
            (D::Entrant, W::Race),
            (D::SurfaceTables, W::Race),
            (D::PhysicsConstants, W::Race),
            (D::TireGrip, W::ThisTick),
            (D::SlipRatio, W::ThisTick),
            (D::SlipDirection, W::ThisTick),
            (D::WheelSteer, W::ThisTick),
            (D::WheelSpin, W::PrevTick),
            (D::PatchVelocity, W::PrevTick),
            (D::Speeds, W::PrevTick),
            (D::WheelLoad, W::PrevTick),
            (D::EffectiveControl, W::ThisTick),
            (D::ControlInput, W::ThisTick),
            (D::EngineTorque, W::ThisTick),
            (D::AeroForces, W::ThisTick),
            (D::CarDt, W::ThisTick),
            (D::RaceHold, W::ThisFrame),
            (D::CarSpec, W::Race),
        ],
        gates: &[G::Paused, G::HoldFreezes, G::RaceState],
    },
    StageSpec {
        stage: TickStage::T9Collisions,
        gt2: "B",
        what: "clear contact flags; per car move + walls; car-to-car contacts; per pair proximity and slipstream (weights by time scale, not mass: H7)",
        iteration: Iteration::PerPair,
        steps: &[
            "per car: clear flags",
            "per car: move + walls (wall response on hit)",
            "car-to-car",
            "per pair: proximity and slipstream",
        ],
        writes: &[
            (D::Position, S::Dynamics),
            (D::Motion, S::Dynamics),
            (D::Contacts, S::Dynamics),
            (D::Proximity, S::Dynamics),
            (D::Draft, S::Dynamics),
            (D::ContactHistory, S::Dynamics),
            (D::DamageClass, S::Dynamics),
            (D::WheelDamage, S::Dynamics),
            (D::HitTimer, S::Dynamics),
        ],
        reads: &[
            (D::MoveVector, W::ThisTick),
            (D::Motion, W::ThisTick),
            (D::Position, W::PrevTick),
            (D::TimeScale, W::PrevTick),
            (D::CarRaceState, W::ThisTick),
            (D::AiState, W::ThisTick),
            (D::Entrant, W::Race),
            (D::Course, W::Race),
            (D::RaceHold, W::ThisFrame),
        ],
        gates: &[G::Paused, G::HoldSkips],
    },
    StageSpec {
        stage: TickStage::T10RoadProbe,
        gt2: "C-E",
        what: "wheel offsets to probe points, four road probes per car, results: heights, surface, bumps, off-course",
        iteration: Iteration::AllCars,
        steps: &[],
        writes: &[(D::Ground, S::RoadProbe), (D::WheelGround, S::RoadProbe)],
        reads: &[
            (D::Position, W::ThisTick),
            (D::BodyBasis, W::PrevTick),
            (D::WheelOffsets, W::PrevTick),
            (D::Course, W::Race),
        ],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T11BodyPose,
        gt2: "F",
        what: "the last car's dt latched; suspension and body pose; the smoke / squeal / sound-mix emitter; body basis; ground plane; wheel spin, speed, speedometer; the classic camera lag spring",
        iteration: Iteration::AllCars,
        steps: &[
            "Dynamics: latch the last car's dt (8003E890's first loop leaves it: H2)",
            "F1 Dynamics: suspension + heave / pitch / roll (velocity final; stroke uses last tick's wheel offsets)",
            "F2 Effects: emitter (last tick's patch velocity)",
            "F3/F4 Dynamics: body basis, wheel offsets, patch velocity",
            "F5 Dynamics: ground plane, copy to previous",
            "F6 Drivetrain: rolling wheel step with the last car's dt (K3); Dynamics: speed, speedometer",
            "F RaceFlow: the lap's top speed = max(top speed, speedometer) (GT2 80030488 writes car+0x724 here, every tick, held or not)",
        ],
        writes: &[
            (D::LastCarDt, S::Dynamics),
            (D::WheelLoad, S::Dynamics),
            (D::Motion, S::Dynamics),
            (D::Position, S::Dynamics),
            (D::Attitude, S::Dynamics),
            (D::BodyBasis, S::Dynamics),
            (D::GroundPlane, S::Dynamics),
            (D::WheelOffsets, S::Dynamics),
            (D::PatchVelocity, S::Dynamics),
            (D::Speeds, S::Dynamics),
            (D::AudioInputs, S::Effects),
            (D::SmokeEmit, S::Effects),
            (D::Dirt, S::Effects),
            (D::Rumble, S::Effects),
            (D::WheelSpin, S::Drivetrain),
            (D::Powertrain, S::Drivetrain),
            (D::LapProgress, S::RaceFlow),
        ],
        reads: &[
            (D::Ground, W::ThisTick),
            (D::WheelGround, W::ThisTick),
            (D::Position, W::ThisTick),
            (D::WheelOffsets, W::PrevTick),
            (D::GroundPlane, W::PrevTick),
            (D::PatchVelocity, W::PrevTick),
            (D::PatchVelocity, W::ThisTick),
            (D::AeroForces, W::ThisTick),
            (D::TireForces, W::ThisTick),
            (D::SlipRatio, W::ThisTick),
            (D::SlipDirection, W::ThisTick),
            (D::Contacts, W::ThisTick),
            (D::HitTimer, W::ThisTick),
            (D::Powertrain, W::ThisTick),
            (D::WheelSteer, W::ThisTick),
            (D::CarDt, W::ThisTick),
            (D::LastCarDt, W::ThisTick),
            (D::CarRaceState, W::ThisTick),
            (D::RaceHold, W::ThisFrame),
        ],
        gates: &[G::Paused, G::HoldFreezes, G::RaceState],
    },
    StageSpec {
        stage: TickStage::T12Progress,
        gt2: "G",
        what: "per car in running order: course distance, lap lines (timed from the clock before its increment: H8), wrong way, the lap record (lap tables, result and points at the player's finish, finish sequence and jingle start), then the race state / pit step; then the sector boards' gaps",
        iteration: Iteration::PerCarRunningOrder,
        steps: &[
            "RaceFlow: distance, lap lines, boards, wrong way, lap record, penalties",
            "Ai: race state and pit step (applies the finish)",
            "RaceFlow: board gaps",
        ],
        writes: &[
            (D::CourseProgress, S::RaceFlow),
            (D::LapProgress, S::RaceFlow),
            (D::SectorBoards, S::RaceFlow),
            (D::HudMessage, S::RaceFlow),
            (D::RaceResult, S::RaceFlow),
            (D::FinishSequence, S::RaceFlow),
            (D::RaceHold, S::RaceFlow),
            (D::CarRaceState, S::Ai),
            (D::AiState, S::Ai),
        ],
        reads: &[
            (D::Position, W::ThisTick),
            (D::Speeds, W::ThisTick),
            (D::Contacts, W::ThisTick),
            (D::CourseProgress, W::PrevTick),
            (D::LapProgress, W::ThisTick),
            (D::RaceClock, W::PrevTick),
            (D::RunningOrder, W::PrevTick),
            (D::CarRaceState, W::ThisTick),
            (D::TireWear, W::ThisTick),
            (D::Ground, W::ThisTick),
            (D::AiState, W::ThisTick),
            (D::CourseTiming, W::Race),
            (D::Course, W::Race),
            (D::Entrant, W::Race),
            (D::RaceSetup, W::Race),
            (D::CarSpec, W::Race),
            (D::AiTable, W::Race),
            (D::PhysicsConstants, W::Race),
            (D::RaceHold, W::ThisFrame),
        ],
        gates: &[G::Paused, G::HoldFreezes],
    },
    StageSpec {
        stage: TickStage::T13Clock,
        gt2: "H",
        what: "race clock +100 (after the lap lines); time-trial ghost bookkeeping (kind 6); licence checks (kind 3)",
        iteration: Iteration::Once,
        steps: &[],
        // (the license check typed: a test that ends marks the car finished and writes
        // the race's license result and time)
        writes: &[
            (D::RaceClock, S::RaceFlow),
            (D::LicenceStatus, S::RaceFlow),
            (D::LapProgress, S::RaceFlow),
            (D::RaceResult, S::RaceFlow),
        ],
        reads: &[
            (D::LapProgress, W::ThisTick),
            (D::RaceHold, W::ThisFrame),
            (D::RaceSetup, W::Race),
        ],
        gates: &[G::Paused, G::HoldSkips],
    },
    StageSpec {
        stage: TickStage::T14RenderTransform,
        gt2: "I",
        what: "render matrix, world position, ground matrix, render velocity, wheel contact points; smoke spawn; the players' rumble words",
        iteration: Iteration::PerCar,
        steps: &[
            "RenderTransform: pose",
            "Effects: smoke spawn from the emitter",
            "Input: the player cars' rumble words",
        ],
        writes: &[
            (D::RenderPose, S::RenderTransform),
            (D::SmokePool, S::Effects),
            (D::PadRumble, S::Input),
        ],
        reads: &[
            (D::Position, W::ThisTick),
            (D::BodyBasis, W::ThisTick),
            (D::GroundPlane, W::ThisTick),
            (D::WheelOffsets, W::ThisTick),
            (D::WheelLoad, W::ThisTick),
            (D::Motion, W::ThisTick),
            (D::Ground, W::ThisTick),
            (D::SmokeEmit, W::ThisTick),
            (D::Rumble, W::ThisTick),
            (D::LapProgress, W::ThisTick),
        ],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T15Rank,
        gt2: "J",
        what: "running order: stable insertion sort by (lap, distance); finished cars frozen once ranked (the sort marks a just-finished car ranked: car+0x728 1 -> 2)",
        iteration: Iteration::Once,
        steps: &[],
        writes: &[(D::RunningOrder, S::RaceFlow), (D::LapProgress, S::RaceFlow)],
        reads: &[
            (D::LapProgress, W::ThisTick),
            (D::CourseProgress, W::ThisTick),
            (D::RunningOrder, W::PrevTick),
        ],
        gates: NOT_PAUSED,
    },
    StageSpec {
        stage: TickStage::T16RubberBand,
        gt2: "K",
        what: "rubber band: each AI car's time scale for the next tick",
        iteration: Iteration::PerAiCar,
        steps: &[],
        writes: &[(D::TimeScale, S::Ai)],
        // (the band also reads the lap state (lap, backward flag, finish) and the pit lane)
        reads: &[
            (D::CourseProgress, W::ThisTick),
            (D::LapProgress, W::ThisTick),
            (D::Ground, W::ThisTick),
            (D::RunningOrder, W::ThisTick),
            (D::RubberBandParams, W::Race),
            (D::RaceSetup, W::Race),
        ],
        gates: &[G::Paused, G::Kinds(&[0, 2, 4, 12])],
    },
];

/// The modern tick: the same stage order (so the AI's input snapshot stays defined), with these differences.
/// Every other lag is kept until a soul-checklist decision removes it (ROADMAP E8).
pub static MODERN_TICK_DIFFERENCES: &[(TickStage, &str)] = &[
    (
        TickStage::T0Input,
        "commands sampled every tick (not latched per 30 Hz frame): quick input combinations stay distinct",
    ),
    (
        TickStage::T11BodyPose,
        "no LastCarDt: the rolling wheel step uses each car's own dt (quirk K3 off)",
    ),
    (
        TickStage::T13Clock,
        "clock += 3000 / tick rate units (tick rates that divide 3000; proposal)",
    ),
];

/// The classic tick as a schedule.
pub fn classic_tick() -> Schedule<StageSpec> {
    Schedule::new("classic tick", CLASSIC_TICK)
}

// ---------------------------------------------------------------------------------------------------------
// The frame

/// One step of the frame loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameStep {
    /// Draw the previous tick's picture (classic: the display object draws before the race frame).
    DrawPrevious,
    /// Pad channel maps, players 1 and 2.
    Pads,
    /// Frame counter, HUD toggle (Select), pause entry.
    FrameHead,
    /// The pause menu (only while paused; skips to the music).
    PauseMenu,
    /// Race hold -= fields per tick; jingle timer.
    RaceHold,
    /// The timers list (smoke aging), time-trial replay restart.
    TimersAndSmoke,
    /// The tick (classic: exactly one; modern: zero or more).
    Tick,
    /// Race-flow timers inside a modern tick (hold, countdown, finish sequence in seconds).
    TickTimers,
    /// Camera per view (classic: after the tick; modern: per tick, interpolated at the picture).
    Camera,
    /// HUD message timers, HUD frame counter, countdown and beeps, finish sequence (may end the drive).
    HudAndTimers,
    /// Exit code check: end the drive.
    ExitCheck,
    /// View set-up and the camera-distance order (modern: before the sound: H9 fixed).
    ViewSetup,
    /// Race music and car sounds (classic: per car in the distance order of the previous tick).
    Sound,
    /// Picture output (modern: this frame's state).
    Render,
    /// Voice table flush (classic: every field; modern: the audio thread).
    AudioFlush,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSpec {
    pub step: FrameStep,
    pub cadence: Cadence,
    pub iteration: Iteration,
    pub writes: &'static [(Data, System)],
    pub reads: &'static [(Data, When)],
    pub gates: &'static [Gate],
    pub note: &'static str,
}

/// The classic frame. In frame specs,
/// `ThisTick` reads data the tick of this frame wrote and `PrevTick` reads data the tick writes later in the frame
/// (so it is last tick's).
pub static CLASSIC_FRAME: &[FrameSpec] = &[
    FrameSpec {
        step: FrameStep::DrawPrevious,
        cadence: Cadence::Frame,
        iteration: Iteration::PerView,
        writes: &[
            (D::DrawOrder, S::ViewSetup),
            (D::Projection, S::ViewSetup),
            (D::Picture, S::Render),
        ],
        reads: &[
            (D::RenderPose, W::PrevTick),
            (D::Camera, W::PrevTick),
            (D::HudCar, W::PrevTick),
            (D::SmokePool, W::PrevTick),
        ],
        gates: &[],
        note: "the picture shows the previous tick; the distance order computed here is what this frame's sound uses (H9)",
    },
    FrameSpec {
        step: FrameStep::Pads,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::Pads, S::Input)],
        reads: &[],
        gates: &[],
        note: "pad channel maps for players 1 and 2",
    },
    FrameSpec {
        step: FrameStep::FrameHead,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::PauseState, S::RaceFlow)],
        reads: &[(D::Pads, W::ThisFrame), (D::FinishSequence, W::PrevTick)],
        gates: &[],
        note: "frame counter; Select toggles the HUD; Start or a lost pad pauses (not after the finish)",
    },
    FrameSpec {
        step: FrameStep::PauseMenu,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::PauseState, S::RaceFlow), (D::DriveExit, S::RaceFlow)],
        reads: &[(D::Pads, W::ThisFrame)],
        gates: &[],
        note: "only while paused: Continue / Exit; then the frame skips to the music",
    },
    FrameSpec {
        step: FrameStep::RaceHold,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::RaceHold, S::RaceFlow)],
        reads: &[(D::RaceSetup, W::Race)],
        gates: NOT_PAUSED,
        note: "hold -= fields per tick (floor 0); the jingle timer counts while running",
    },
    FrameSpec {
        step: FrameStep::TimersAndSmoke,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::SmokePool, S::Effects)],
        reads: &[],
        gates: NOT_PAUSED,
        note: "smoke aging (once per frame, before the tick); the time-trial lap replay restart (kind 6)",
    },
    FrameSpec {
        step: FrameStep::Tick,
        cadence: Cadence::Tick,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[],
        gates: NOT_PAUSED,
        note: "exactly one classic tick (CLASSIC_TICK); its writes count as this step's",
    },
    FrameSpec {
        step: FrameStep::Camera,
        cadence: Cadence::Frame,
        iteration: Iteration::PerView,
        writes: &[(D::Camera, S::Camera)],
        reads: &[
            (D::RenderPose, W::ThisTick),
            (D::CourseProgress, W::ThisTick),
            (D::LapProgress, W::ThisTick),
            (D::RunningOrder, W::ThisTick),
            (D::Countdown, W::PrevTick),
        ],
        gates: NOT_PAUSED,
        note: "view 0, and view 1 in split screen; reads stage I's pose of this tick (no camera lags its car)",
    },
    FrameSpec {
        step: FrameStep::HudAndTimers,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[
            (D::HudCar, S::Hud),
            (D::HudFrameCounter, S::Hud),
            (D::Countdown, S::RaceFlow),
            (D::FinishSequence, S::RaceFlow),
            (D::DriveExit, S::RaceFlow),
        ],
        reads: &[
            (D::RaceHold, W::ThisFrame),
            (D::LapProgress, W::ThisTick),
            (D::Pads, W::ThisFrame),
        ],
        gates: NOT_PAUSED,
        note: "message timers -1, HUD frame counter, countdown beeps / GO / race music start, finish sequence",
    },
    FrameSpec {
        step: FrameStep::ExitCheck,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[(D::DriveExit, W::ThisFrame)],
        gates: &[],
        note: "exit code != 0 ends the drive (1 replay stream over, 2 Exit)",
    },
    FrameSpec {
        step: FrameStep::Sound,
        cadence: Cadence::Frame,
        iteration: Iteration::PerCar,
        writes: &[(D::CarVoices, S::Sound)],
        reads: &[
            (D::AudioInputs, W::ThisTick),
            (D::Powertrain, W::ThisTick),
            (D::Contacts, W::ThisTick),
            (D::DrawOrder, W::ThisFrame),
            (D::Camera, W::ThisFrame),
        ],
        gates: &[],
        note: "music, then car sounds per car in the distance order computed by DrawPrevious from last tick's poses (H9, kept in classic)",
    },
    FrameSpec {
        step: FrameStep::AudioFlush,
        cadence: Cadence::Field,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[(D::CarVoices, W::ThisFrame)],
        gates: &[],
        note: "voice table to the output, every video field (60 Hz)",
    },
];

/// The modern frame (proposal): zero or more ticks at the free rate, then the view set-up,
/// the sound and the picture from this frame's state.
pub static MODERN_FRAME: &[FrameSpec] = &[
    FrameSpec {
        step: FrameStep::Pads,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::Pads, S::Input)],
        reads: &[],
        gates: &[],
        note: "pads sampled per picture; T0 also samples per tick where the input service allows",
    },
    FrameSpec {
        step: FrameStep::FrameHead,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::PauseState, S::RaceFlow)],
        reads: &[(D::Pads, W::ThisFrame)],
        gates: &[],
        note: "pause, HUD toggle",
    },
    FrameSpec {
        step: FrameStep::PauseMenu,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[(D::PauseState, S::RaceFlow), (D::DriveExit, S::RaceFlow)],
        reads: &[(D::Pads, W::ThisFrame)],
        gates: &[],
        note: "only while paused",
    },
    FrameSpec {
        step: FrameStep::TickTimers,
        cadence: Cadence::Tick,
        iteration: Iteration::Once,
        writes: &[
            (D::RaceHold, S::RaceFlow),
            (D::Countdown, S::RaceFlow),
            (D::FinishSequence, S::RaceFlow),
            (D::SmokePool, S::Effects),
        ],
        reads: &[(D::RaceSetup, W::Race)],
        gates: NOT_PAUSED,
        note: "per tick, before it: the hold, countdown and finish sequence in seconds; smoke aging",
    },
    FrameSpec {
        step: FrameStep::Tick,
        cadence: Cadence::Tick,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[],
        gates: NOT_PAUSED,
        note: "N ticks of the modern tick (same stage order; MODERN_TICK_DIFFERENCES)",
    },
    FrameSpec {
        step: FrameStep::Camera,
        cadence: Cadence::Tick,
        iteration: Iteration::PerView,
        writes: &[(D::Camera, S::Camera)],
        reads: &[
            (D::RenderPose, W::ThisTick),
            (D::CourseProgress, W::ThisTick),
            (D::LapProgress, W::ThisTick),
            (D::RunningOrder, W::ThisTick),
        ],
        gates: NOT_PAUSED,
        note: "per tick, owns the lag spring (each car's own dt); the picture interpolates between the last two ticks",
    },
    FrameSpec {
        step: FrameStep::HudAndTimers,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[
            (D::HudCar, S::Hud),
            (D::HudFrameCounter, S::Hud),
            (D::DriveExit, S::RaceFlow),
        ],
        reads: &[(D::LapProgress, W::ThisTick), (D::FinishSequence, W::ThisTick)],
        gates: NOT_PAUSED,
        note: "HUD state per picture (free to redesign)",
    },
    FrameSpec {
        step: FrameStep::ExitCheck,
        cadence: Cadence::Frame,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[(D::DriveExit, W::ThisFrame)],
        gates: &[],
        note: "end the drive",
    },
    FrameSpec {
        step: FrameStep::ViewSetup,
        cadence: Cadence::Frame,
        iteration: Iteration::PerView,
        writes: &[(D::DrawOrder, S::ViewSetup), (D::Projection, S::ViewSetup)],
        reads: &[(D::RenderPose, W::ThisTick), (D::Camera, W::ThisFrame)],
        gates: &[],
        note: "from this frame's poses: the sound below uses this frame's order (H9 fixed)",
    },
    FrameSpec {
        step: FrameStep::Sound,
        cadence: Cadence::Frame,
        iteration: Iteration::PerCar,
        writes: &[(D::CarVoices, S::Sound)],
        reads: &[
            (D::AudioInputs, W::ThisTick),
            (D::Powertrain, W::ThisTick),
            (D::DrawOrder, W::ThisFrame),
            (D::Camera, W::ThisFrame),
        ],
        gates: &[],
        note: "voice parameters for this picture",
    },
    FrameSpec {
        step: FrameStep::Render,
        cadence: Cadence::Frame,
        iteration: Iteration::PerView,
        writes: &[(D::Picture, S::Render)],
        reads: &[
            (D::RenderPose, W::ThisTick),
            (D::Camera, W::ThisFrame),
            (D::Projection, W::ThisFrame),
            (D::HudCar, W::ThisFrame),
            (D::SmokePool, W::ThisTick),
        ],
        gates: &[],
        note: "this frame's state, not the previous tick's (the one-frame render lag fixed)",
    },
    FrameSpec {
        step: FrameStep::AudioFlush,
        cadence: Cadence::Field,
        iteration: Iteration::Once,
        writes: &[],
        reads: &[(D::CarVoices, W::ThisFrame)],
        gates: &[],
        note: "the audio thread's own rate",
    },
];

// ---------------------------------------------------------------------------------------------------------
// Race init and the steps around the drive that draw random numbers

/// Steps outside the tick, in order (the drive's init, the event build and the
/// result page). Random draws happen **only** here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupSpec {
    pub step: &'static str,
    pub cadence: Cadence,
    pub writes: &'static [(Data, System)],
    pub draws: &'static [RngStream],
}

pub static RACE_SETUP: &[SetupSpec] = &[
    SetupSpec {
        step: "event build (GT Mode): opponents, random course, prize-car colors, free-race field",
        cadence: Cadence::Session,
        writes: &[(D::RaceSetup, S::Setup), (D::EventRules, S::Setup)],
        draws: &[
            RngStream::Opponents,
            RngStream::CoursePick,
            RngStream::PrizeColors,
            RngStream::FreeField,
        ],
    },
    SetupSpec {
        step: "init: pools; race state cleared once per session; course index",
        cadence: Cadence::Race,
        writes: &[],
        draws: &[],
    },
    SetupSpec {
        step: "init: race hold 180 fields (licence 120; 0 for a rolling start); jingle timer 0",
        cadence: Cadence::Race,
        writes: &[(D::RaceHold, S::RaceFlow)],
        draws: &[],
    },
    SetupSpec {
        step: "init: race music drawn (BGM = draw % 6), start jingle; the hold raised to the jingle's length",
        cadence: Cadence::Race,
        writes: &[(D::RaceHold, S::RaceFlow)],
        draws: &[RngStream::Music],
    },
    SetupSpec {
        step: "init: frames-per-tick factor; replay data",
        cadence: Cadence::Race,
        writes: &[],
        draws: &[],
    },
    SetupSpec {
        step: "init: car models and engine sounds (loads)",
        cadence: Cadence::Race,
        writes: &[],
        draws: &[],
    },
    SetupSpec {
        step: "init: course load; trackside boards drawn from the set-up's board seed",
        cadence: Cadence::Race,
        writes: &[(D::Course, S::Setup), (D::CourseTiming, S::Setup)],
        draws: &[RngStream::Boards],
    },
    SetupSpec {
        step: "init: smoke pool",
        cadence: Cadence::Race,
        writes: &[(D::SmokePool, S::Effects)],
        draws: &[],
    },
    SetupSpec {
        step: "init: race state: tick rate; lap tables and result cleared (not in replays); surface tables, AI table, rubber band constants",
        cadence: Cadence::Race,
        writes: &[
            (D::SurfaceTables, S::Setup),
            (D::PhysicsConstants, S::Setup),
            (D::AiTable, S::Setup),
            (D::RubberBandParams, S::Setup),
            (D::RaceResult, S::RaceFlow),
        ],
        draws: &[],
    },
    SetupSpec {
        step: "init: each car: spec -> car constants, grid slot, driver kind; AI state reset, pit box",
        cadence: Cadence::Race,
        writes: &[
            (D::CarSpec, S::Setup),
            (D::Entrant, S::Setup),
            (D::AiState, S::Ai),
            (D::CarRaceState, S::Ai),
        ],
        draws: &[],
    },
    SetupSpec {
        step: "init: timing (clock 0, boards empty, the 2-hour flag); running order and contact history",
        cadence: Cadence::Race,
        writes: &[
            (D::RaceClock, S::RaceFlow),
            (D::SectorBoards, S::RaceFlow),
            (D::RunningOrder, S::RaceFlow),
            (D::ContactHistory, S::Dynamics),
        ],
        draws: &[],
    },
    SetupSpec {
        step: "init: the camera step once per view",
        cadence: Cadence::Race,
        writes: &[(D::Camera, S::Camera)],
        draws: &[],
    },
    SetupSpec {
        step: "init: pause menu reset; HUD (countdown = hold + 240, finish sequence none); exit code 0",
        cadence: Cadence::Race,
        writes: &[
            (D::PauseState, S::RaceFlow),
            (D::Countdown, S::RaceFlow),
            (D::FinishSequence, S::RaceFlow),
            (D::DriveExit, S::RaceFlow),
        ],
        draws: &[],
    },
    SetupSpec {
        step: "result page: page object spin (4 draws); prize car on a single-race win / championship won",
        cadence: Cadence::Session,
        writes: &[],
        draws: &[RngStream::ResultPage, RngStream::Prize],
    },
];

#[cfg(test)]
mod tests;
