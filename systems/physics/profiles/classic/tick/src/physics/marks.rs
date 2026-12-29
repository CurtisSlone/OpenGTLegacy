//! The spec expansion's branch marks (CHARTER section 7; the pattern of [`race::marks`]).
//!
//! Every branch of [`super::spec_expand`] calls [`reach`]. Each entry below says whether a captured fixture runs
//! through it (`Fixture`: `gt2-fixtures`' `spec_expansion` test over the six cars of 05357 and the capture corpus) or
//! not (`NoFixture`: read from the code only).
//!
//! Nothing is counted: `reach` is a
//! no-op.

crate::branch_marks! {
    system = "spec_expand";
    // ---- spec fix-ups (80031954, 80034770)
    LayoutClamped = NoFixture, "spec: drive layout >= 5 set to 0 (FR)";
    GearRefill = Fixture, "gearbox: adjustable box without held ratios refilled from the auto level (800346EC)";
    // ---- drive code (80075F80)
    DriveRear = Fixture, "drive code: FR / MR / RR";
    DriveFront = Fixture, "drive code: FF";
    DriveAwdMode0 = Fixture, "drive code: 4WD mode 0";
    DriveAwdMode1 = Fixture, "drive code: 4WD mode 1";
    DriveAwdMode2 = Fixture, "drive code: 4WD mode 2 (fixed split)";
    DriveAwdMode3 = Fixture, "drive code: 4WD mode 3 (yaw split)";
    DriveAwdMode4 = Fixture, "drive code: 4WD mode 4";
    DriveAwdOtherMode = NoFixture, "drive code: 4WD with a mode outside 0..4 (the code is left unset)";
    DriveAwdDirt = Fixture, "drive code: 4WD on a dirt course (mode 4 forced)";
    // ---- differentials (80034770)
    LsdLetterUnknown = NoFixture, "diff: an LSD letter outside the overlay's table (raw byte kept)";
    DiffOpen = Fixture, "diff: kinds 0..2 (no LSD terms)";
    DiffLsd = Fixture, "diff: kinds 3, 4, 6 (initial torque, accel, decel)";
    DiffViscous = Fixture, "diff: kind 5 (viscous)";
    DiffTorqueTransfer = Fixture, "diff: kind 7";
    DiffRaw = NoFixture, "diff: a raw kind > 7 (no terms)";
    // ---- gearbox (80034770)
    TwoSpeedBox = Fixture, "gearbox: 2-speed box (coupling floor, clutch rpm = idle)";
    ClutchRpmRaised = NoFixture, "gearbox: clutch rpm raised to idle + 500";
    DownshiftFromClutch = Fixture, "gearbox: downshift rpm = clutch rpm + 500";
    DownshiftFromRatio = Fixture, "gearbox: downshift rpm from the ratio step - 500";
    ClutchInertiaKept = NoFixture, "gearbox: clutch inertia 0 (record values kept)";
    WheelInertiaZero = NoFixture, "gearbox: wheel inertia 0 on an axle (terms kept)";
    // ---- tires (80031488, 800316A0, 8003B544)
    SlipNoDriveSide = NoFixture, "tire: slip curve without drive-side points (GT2 writes before the table)";
    CompoundGripDefault = NoFixture, "tire: compound grip 0 taken as 100";
    CompoundBelow175 = Fixture, "tire: compound grip below 175 (wear terms / 100)";
    CompoundFrom175 = Fixture, "tire: compound grip 175 and up (wear terms / 50)";
    CompoundFloor = NoFixture, "tire: compound wear term floored at 512";
    ChassisGripDefault = NoFixture, "tire: chassis grip 0 taken as 100";
    AiGripScaled = Fixture, "tire: an AI car's axle grip scaled by the event";
    AiGripDefault = NoFixture, "tire: an AI car with event grip byte 0 (100)";
    SteerLimitClamped = NoFixture, "steering: the limit clamped to 341";
    SteerLimitNoPeak = NoFixture, "steering: no positive cornering force (limit 90 degrees, then clamped)";
    SurfaceGripDefault = Fixture, "surface grip: byte 0 taken as 100 %";
    // ---- steering, aero, brakes
    DirtAnalogRate = Fixture, "steering: dirt course analog rate 1479";
    NoSteerBands = NoFixture, "steering: no speed bands";
    BrakeRatios = Fixture, "brakes: both axles braked (radius ratios built)";
    BrakeAxleMissing = NoFixture, "brakes: an axle without brakes (no radius ratios)";
    // ---- inertias, mass
    YawInertia = Fixture, "inertia: yaw from the spec";
    YawInertiaFloor = NoFixture, "inertia: yaw floored at 12000";
    YawInertiaKept = NoFixture, "inertia: yaw 0 (record value kept)";
    PitchInertia = Fixture, "inertia: pitch from the spec";
    PitchInertiaKept = NoFixture, "inertia: pitch 0 (record value kept)";
    RollInertia = Fixture, "inertia: roll from the spec";
    RollInertiaFloor = NoFixture, "inertia: roll floored at 12000";
    RollInertiaKept = NoFixture, "inertia: roll 0 (record value kept)";
    MassFloor = NoFixture, "mass: under 900 kg raised";
    SprungMass = Fixture, "mass: sprung mass positive (inverse, axle weights, CG terms rescaled)";
    SprungMassNone = NoFixture, "mass: sprung mass not positive (terms kept)";
    RideHeightCap = NoFixture, "CG terms: mean ride height capped at 819";
    CgTermNegative = Fixture, "CG terms: the height correction negative (0)";
    // ---- suspension (80030F40, 80030D4C, 800312A8)
    DamperFit = Fixture, "damper: fit made";
    DamperFitSkipped = NoFixture, "damper: points do not fit (coefficients 0)";
    DamperScaleZero = NoFixture, "damper: speed scale 0 (division by zero)";
    SpringZero = NoFixture, "suspension: spring rate 0 (no static deflection)";
    BumpTravelCap = NoFixture, "suspension: bump travel limited by the ride height";
    DroopCap = Fixture, "suspension: droop capped where the spring holds the unsprung weight";
    // ---- engine (80075238, 80074FD8)
    RevLimitFromCurve = NoFixture, "engine: rev limit 0 (last curve point)";
    RevLimitFloor = Fixture, "engine: rev limit raised to redline + 500";
    TorqueLastPointCopied = NoFixture, "engine: last torque point 0 copied from the one before";
    Turbo = Fixture, "engine: turbo fitted";
    TurboSecondStage = Fixture, "engine: turbo second stage";
    // ---- top speed (80030C08, 800308FC)
    TopSpeedOneSpeed = Fixture, "top speed: 1-speed box (constant)";
    TopSpeedUpshift = Fixture, "top speed: the scan moves to the next gear";
    TopSpeedFound = Fixture, "top speed: a speed where drive beats resistance";
}
