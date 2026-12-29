//! The classic physics stages' branch marks (CHARTER 7), one table per module. Declared coverage is checked by
//! gt2-fixtures' `physics_classic` test (the 05357 slice capture: every tick, all six cars, open loop).

/// T1 time step, T2 aero, T3's torque lookup.
pub mod step {
    crate::branch_marks! {
        system = "physics_step";
        TimeScaleOne = Fixture, "time step: time scale 1.0 (tick dt, rate << 12)";
        TimeScaled = Fixture, "time step: scaled dt and (rate << 24) / scale";
        TimeScaleZero = NoFixture, "time step: time scale 0 (the reciprocal divides by zero: MIPS result)";
        DraftBuild = Fixture, "aero: slipstream input, the draft factor builds";
        DraftCapped = Fixture, "aero: draft factor capped at 1";
        DraftDecay = Fixture, "aero: no slipstream, the draft factor decays";
        DraftFloor = Fixture, "aero: draft factor floored at 0";
        DragForward = Fixture, "aero: moving forward (drag negative)";
        DragReverse = NoFixture, "aero: moving backward (drag positive)";
    }
}

/// T3 grip and wear, T4 slip direction, T6 wheel angles and slip ratio, T8's tire curves and forces.
pub mod tires {
    crate::branch_marks! {
        system = "tires";
        WearOn = NoFixture, "grip: tire wear on (not in the pit lane)";
        WearAtMax = NoFixture, "grip: wear at the maximum (floor)";
        WearPastKnee = NoFixture, "grip: wear past the knee";
        WearToKnee = NoFixture, "grip: wear 0..knee";
        WearCold = NoFixture, "grip: cold tire (new..0)";
        WearBelowNew = NoFixture, "grip: below the new-tire start";
        SurfaceOffTarmac = Fixture, "grip: surface other than tarmac";
        FadeFull = Fixture, "slip direction: patch speed above 10 km/h (fade 1)";
        FadeZero = Fixture, "slip direction: below 1 km/h (fade 0, direction 0)";
        FadeRamp = Fixture, "slip direction: fade ramp 1..10 km/h";
        SteerLeft = Fixture, "wheel angles: steering >= 0 (FL the inner wheel)";
        SteerRight = Fixture, "wheel angles: steering < 0";
        Misaligned = NoFixture, "wheel angles: damage class 2 adds the wall-hit misalignment";
        SlowSpinBelow = NoFixture, "slip ratio: |spin| <= 70, spin < ground";
        SlowSpinAbove = NoFixture, "slip ratio: |spin| <= 70, spin > ground";
        SlowSpinEqual = Fixture, "slip ratio: |spin| <= 70, equal";
        ForwardSpinFaster = Fixture, "slip ratio: spin > 70, spin >= ground (over the spin)";
        GroundStill = NoFixture, "slip ratio: ground |d| <= 70 (ratio 0)";
        ForwardGroundFaster = Fixture, "slip ratio: spin > 70, ground faster (over the ground)";
        BackwardSpinFaster = NoFixture, "slip ratio: spin < -70, spin <= ground";
        BackwardGroundFaster = NoFixture, "slip ratio: spin < -70, ground slower than the spin";
        RatioClamped = NoFixture, "slip ratio: clamped to +-1";
        LowSpeedScale = Fixture, "slip ratio: scaled below 20 km/h of reference speed";
        LateralFoldBack = NoFixture, "lateral curve: slip angle < -90 deg";
        LateralNegative = Fixture, "lateral curve: -90..0 deg";
        LateralPositive = Fixture, "lateral curve: 0..90 deg";
        LateralFoldFront = NoFixture, "lateral curve: >= 90 deg";
        LongDriveSide = Fixture, "forces: longitudinal drive side";
        LongBrakeSide = Fixture, "forces: longitudinal brake side";
        LateralFadeZero = Fixture, "forces: lateral fade 0 (no force)";
        LateralRolling = Fixture, "forces: lateral, wheel rolling forward";
        LateralBackward = NoFixture, "forces: lateral, spin <= 0 (heading + 180)";
        LateralCapPlus = Fixture, "forces: lateral capped +";
        LateralCapMinus = Fixture, "forces: lateral capped -";
        Sticking = Fixture, "forces: low-speed sticking term";
        StickingSaturated = NoFixture, "forces: sticking term saturated";
    }
}

/// T7: the assist measures, TCS, ASC, ABS.
pub mod assists {
    crate::branch_marks! {
        system = "assists";
        PlayerPath = Fixture, "assists: player settings (the car's own TCS / ASC)";
        AiPath = Fixture, "assists: AI settings (the AI table row)";
        NoAssists = NoFixture, "assists: control type other (ghost): none";
        PlayerTcs = NoFixture, "assists: the player's TCS gate on";
        MeasureMoving = Fixture, "measures: moving forward";
        UndersteerSameSign = Fixture, "measures: steering and yaw rate the same sign";
        Understeer = Fixture, "measures: turning less than asked (understeer share)";
        SlideOpposed = Fixture, "measures: body slip opposes the yaw rate (slide measure)";
        SlideCapped = NoFixture, "measures: slide measure capped at 1";
        TcsEngaged = Fixture, "TCS: clutch engaged, torque and throttle on";
        TcsFront = Fixture, "TCS: front axle driven";
        TcsRear = Fixture, "TCS: rear axle driven";
        TcsCut = Fixture, "TCS: throttle cut below 1";
        TcsZero = Fixture, "TCS: throttle cut to 0";
        AbsUndersteerRelief = Fixture, "ABS: understeer relief of the target slip";
        AscBrake = Fixture, "ASC: the outer front wheel braked";
        AscCapped = Fixture, "ASC: the wheel's demand capped at 1";
        AbsScaled = Fixture, "ABS: a braked wheel's demand scaled";
        AbsFloor = Fixture, "ABS: scaled to 0, kept at the minimum (1)";
        AbsReleased = Fixture, "ABS: factor clamped to 0";
    }
}

/// T8 outside the drivetrain: brakes, clutch phase, rolling resistance, force sums, gear step, yaw, velocity, wear,
/// retire, move vector.
pub mod motion {
    crate::branch_marks! {
        system = "motion";
        OneSpeedClutch = NoFixture, "clutch: 1-speed box";
        ClutchFastForward = NoFixture, "clutch: phase 0, requested, fast forward";
        ClutchFastReverse = NoFixture, "clutch: phase 0, requested, fast reverse";
        ClutchToShift = NoFixture, "clutch: phase 0, throttle above 1/4 -> phase 3";
        ClutchToLaunch = Fixture, "clutch: phase 0, slow, rpm above the clutch rpm -> phase 2";
        ClutchRequestCleared = NoFixture, "clutch: phase 0, slow, rpm low: request cleared";
        ClutchReleased = NoFixture, "clutch: phase 1, request released -> phase 0";
        TwoSpeedTarget = NoFixture, "clutch: phase 1, 2-speed coupling target";
        SlipTarget = Fixture, "clutch: phase 2 / 3 target";
        ShiftThrottleOff = Fixture, "clutch: phase 3 throttle 0";
        ShiftThrottleOn = Fixture, "clutch: phase 3 throttle 1";
        Handbrake = NoFixture, "brakes: handbrake torque";
        RollingForward = Fixture, "rolling resistance: forward";
        RollingReverse = NoFixture, "rolling resistance: reverse";
        RollingAtRest = Fixture, "rolling resistance: at rest";
        InertiaMassOnly = Fixture, "integration: no free wheel inertia (mass only)";
        InertiaSum = Fixture, "integration: wheel inertia added";
        SpeedZero = Fixture, "integration: speed 0 after the drive sum (no brake sum)";
        BrakeSameSign = Fixture, "integration: brake sum keeps the direction";
        BrakeStop = NoFixture, "integration: brake sum crossed zero (stop)";
        GearOneSpeed = NoFixture, "gear step: 1-speed";
        GearTwoSpeed = NoFixture, "gear step: 2-speed (forward / reverse)";
        GearBox = Fixture, "gear step: gearbox";
        EngineFree = Fixture, "gear step: phase 0 (engine free)";
        IdleFloor = Fixture, "gear step: phase 0 idle floor";
        Engaged = Fixture, "gear step: phase 1 (engaged)";
        TwoSpeedCoupling = NoFixture, "gear step: phase 1, 2-speed coupling";
        SlipCrossed = Fixture, "gear step: phase 2 / 3 crossed -> engaged";
        ShiftAboveLimit = NoFixture, "gear step: phase 3, the clutch target at or below idle -> declutched";
        LaunchBrakeAbort = NoFixture, "gear step: phase 2, full brake below the limit + 500 -> 0";
        EngineSpeedNegative = NoFixture, "gear step: engine speed < 0 -> 0";
        EngineSpeedCapped = NoFixture, "gear step: engine speed capped at the limit + 10";
        RpmIdleFloor = NoFixture, "rpm: idle floor";
        YawSkipped = Fixture, "yaw: airborne (skipped)";
        YawClampPlus = NoFixture, "yaw rate clamped +";
        YawClampMinus = NoFixture, "yaw rate clamped -";
        Parked = Fixture, "velocity: held / parked / pit timer (zeroed)";
        Airborne = Fixture, "velocity: airborne (no integration)";
        RestClamp = NoFixture, "velocity: rest clamp (stopped)";
        Integrate = Fixture, "velocity: moving (integrate)";
        ContactImpulse = Fixture, "velocity: contact impulse";
        WearPitLane = NoFixture, "wear: car in the pit lane (skipped)";
        WearOffTarmac = NoFixture, "wear: off tarmac (no wear)";
        WearAccumulated = NoFixture, "wear: accumulated";
        WearRateCapped = NoFixture, "wear: rate capped at 255";
        RetireSkippedKind = NoFixture, "retire: race kind 3 / 6 (skipped)";
        RetireLowGrip = NoFixture, "retire: a tire below the low-grip threshold";
        RetireDamaged = NoFixture, "retire: damage class 2 with a misaligned wheel";
        RetireFlag = NoFixture, "retire: flags set (pit request for AI cars)";
        GearChoiceTimer = NoFixture, "gear choice: pit timer running";
        GearChoiceShiftTimer = Fixture, "gear choice: shift timer counting";
        GearChoiceReverse = NoFixture, "gear choice: reverse request";
        GearChoiceLaunch = NoFixture, "gear choice: moving in neutral -> 1";
        GearChoiceSlowFirst = Fixture, "gear choice: throttle, slow, not 1st -> 1";
        GearChoiceBackward = NoFixture, "gear choice: moving backward in gear -> reverse";
        GearChoiceOverSpeed = Fixture, "gear choice: above the gear's speed -> up";
        GearChoiceFirstBand = Fixture, "gear choice: 1st gear band";
        GearChoiceTopBand = Fixture, "gear choice: top gear band";
        GearChoiceLoadedBand = Fixture, "gear choice: engine throttle above 3/4 (lower band)";
        GearChoiceFront = Fixture, "gear choice: layout front (FF / 4WD mode 0)";
        GearChoiceBoth = Fixture, "gear choice: layout both axles (4WD 1, 4)";
        GearChoiceRear = Fixture, "gear choice: layout rear (FR, 4WD 2, 3)";
        GearChoiceDown = Fixture, "gear choice: rpm below the band -> down";
        GearChoiceDownUnloaded = Fixture, "gear choice: down refused, unloaded wheel";
        GearChoiceDownSlip = NoFixture, "gear choice: down refused, slip past the brake peak";
        GearChoiceUp = Fixture, "gear choice: rpm above the band -> up";
        GearChoiceUpUnloaded = NoFixture, "gear choice: up refused, unloaded wheel";
        GearChoiceUpSpin = Fixture, "gear choice: up refused, wheelspin past the drive peak";
        ManualReverse = NoFixture, "gear choice (manual): reverse request";
        ManualNeutral = NoFixture, "gear choice (manual): neutral with throttle -> gear for speed";
        ManualTimer = NoFixture, "gear choice (manual): shift timer";
        ManualUp = NoFixture, "gear choice (manual): up";
        ManualDown = NoFixture, "gear choice (manual): down";
        GearForSpeedNegative = NoFixture, "gear for speed: speed < 0";
        GearForSpeedFound = NoFixture, "gear for speed: found";
        TargetRear = Fixture, "shift target: code 0 / 4 / 5 (rear axle)";
        TargetFront = Fixture, "shift target: code 1 / 2 (front axle)";
        TargetMean = Fixture, "shift target: code 3 (mean)";
        TargetSplit = NoFixture, "shift target: code 6 (split)";
        TargetReverse = NoFixture, "shift target: reverse gear";
        FwdRevForward = NoFixture, "forward / reverse box: forward engaged";
        FwdRevReverse = NoFixture, "forward / reverse box: reverse engaged";
        FwdRevPhase = NoFixture, "forward / reverse box: phase set (2-speed)";
        PhaseOnShift = Fixture, "gear shift: clutch phase set on a change";
    }
}

/// T8's drivetrain (`80046A78`'s four calls and their callees).
pub mod drivetrain {
    crate::branch_marks! {
        system = "drivetrain";
        SpinForward = Fixture, "wheel torque: spin > 0";
        SpinBackward = NoFixture, "wheel torque: spin < 0";
        SpinZero = Fixture, "wheel torque: spin 0";
        ActiveSlow = NoFixture, "active diff: below 10 km/h";
        ActiveGainZero = NoFixture, "active diff: gain 0";
        ActiveRightSlower = NoFixture, "active diff: right slower";
        ActiveRightFaster = NoFixture, "active diff: right faster";
        ActiveEqual = NoFixture, "active diff: equal";
        Box1 = NoFixture, "drive axles: 1-speed box";
        Box2 = NoFixture, "drive axles: 2-speed box";
        Engine = Fixture, "drive axles: engine (>= 3 gears)";
        Declutched = Fixture, "drive axles: phase 0 (declutched)";
        PhaseEngaged = Fixture, "drive axles: phase 1 (engaged)";
        LaunchDrive = Fixture, "drive axles: phase 2, engine torque > 0";
        LaunchOverrun = NoFixture, "drive axles: phase 2, overrun";
        PhaseShift = Fixture, "drive axles: phase 3 (shift)";
        ReverseGear = NoFixture, "drive axles: reverse gear";
        Code0 = Fixture, "drive axles: code 0 (rear)";
        Code1 = Fixture, "drive axles: code 1 (front)";
        Code2 = NoFixture, "drive axles: code 2";
        Code3 = Fixture, "drive axles: code 3";
        Code4 = NoFixture, "drive axles: code 4";
        Code5 = NoFixture, "drive axles: code 5";
        Code6 = NoFixture, "drive axles: code 6";
        Code4Locked = NoFixture, "drive axles: code 4 locked (100 % / overrun / reverse)";
        Code5Lock = NoFixture, "drive axles: code 5 coupling locked";
        LockHeld = NoFixture, "drive axles: lock flag held (one shaft)";
        LockCleared = NoFixture, "drive axles: lock flag cleared";
        CouplingSlip = NoFixture, "drive axles: center slipping at the limit";
        OneShaft = NoFixture, "drive axles: locked center (one shaft)";
        OneShaftLicence = NoFixture, "drive axles: one shaft, licence override";
        OneShaftBrakeStop = NoFixture, "drive axles: one shaft, brake stop";
        MeanSpeed = Fixture, "drive axles: code 3 mean and difference";
        MeanSignClamp = Fixture, "drive axles: code 3 difference sign clamp";
        AxleIntegration = Fixture, "drive axles: axles one by one";
        AxleBrakeStop = NoFixture, "drive axles: axle brake stop";
        AxlesCrossed = NoFixture, "drive axles: coupled axle speeds crossed";
        LockSet = NoFixture, "drive axles: lock flag set";
        DiffNone = Fixture, "axle diffs: kind 0 (no differential: wheels apart)";
        DiffLocked = NoFixture, "axle diffs: kind 1 (locked)";
        DiffOpen = Fixture, "axle diffs: kind 2 (open)";
        DiffLsd = Fixture, "axle diffs: kind 3 (LSD)";
        DiffLsdB = Fixture, "axle diffs: kind 4";
        DiffViscous = Fixture, "axle diffs: kind 5 (viscous)";
        DiffYaw = NoFixture, "axle diffs: kind 6";
        DiffTorqueTransfer = NoFixture, "axle diffs: kind 7";
        LsdLockHeld = Fixture, "axle diffs: LSD lock held";
        LsdLockReleased = Fixture, "axle diffs: LSD lock released";
        Transfer = Fixture, "axle diffs: LSD / viscous torque transfer";
        WheelBrakeStop = NoFixture, "axle diffs: free wheel brake stop";
        OpenSignClamp = Fixture, "axle diffs: open / LSD difference sign clamp";
        LsdLockSet = Fixture, "axle diffs: LSD lock set";
        LockedAxle = Fixture, "axle diffs: locked axle (both wheels one speed)";
        Box1Slow = NoFixture, "1-speed: speed < 3414";
        Box1Low = NoFixture, "1-speed: speed < 11380";
        Box1Band = NoFixture, "1-speed: speed band (linear)";
        Box1Fast = NoFixture, "1-speed: speed > 130 km/h";
        Box1Halve = NoFixture, "1-speed: target halving";
        Box1Load = NoFixture, "1-speed: load term";
        Box1Sound = NoFixture, "1-speed: sound flag";
        Box2Gear1 = NoFixture, "2-speed: gear 1 engaged";
        Box2Slew = NoFixture, "2-speed: slew";
        Box2SlewClamp = NoFixture, "2-speed: slew clamp";
        CouplingLock = NoFixture, "center coupling: locked";
        CouplingYawLow = NoFixture, "center coupling: lateral g < 1/4";
        CouplingYawMid = NoFixture, "center coupling: lateral g 1/4..1";
        CouplingYawHigh = NoFixture, "center coupling: lateral g >= 1";
        CouplingSaturated = NoFixture, "center coupling: saturated";
        NoTurbo = Fixture, "engine output: no turbo";
        Turbo = Fixture, "engine output: turbo";
        BlowOffArmed = Fixture, "engine output: blow-off armed";
        BlowOffReset = Fixture, "engine output: blow-off -1 reset";
        BlowOffSet = Fixture, "engine output: blow-off set -1";
        Delivered = Fixture, "engine output: delivered below the cap";
        TurboSound = Fixture, "engine output: sound byte";
        FuelCutSet = Fixture, "limiter: fuel cut set";
        FuelCutCleared = Fixture, "limiter: fuel cut cleared";
        FuelCut = Fixture, "limiter: cut (no torque)";
        SlipGainAbove = Fixture, "clutch slip gain: above the knee";
        SlipGainCapped = Fixture, "clutch slip gain: capped";
    }
}

/// T11: the suspension and body step, ground plane, ground speed and rolling step.
pub mod body {
    crate::branch_marks! {
        system = "body";
        Parked = NoFixture, "car parked (race state 7): skipped";
        Bottomed = Fixture, "suspension: a wheel bottomed (first pass)";
        FullDroop = Fixture, "wheel: full droop";
        StrokeMinClamp = Fixture, "wheel: stroke at the bump-stop minimum";
        BumpRubber = Fixture, "wheel: bump rubber";
        Rebound = Fixture, "wheel: damper rebound side";
        ReboundClamp = Fixture, "wheel: rebound speed clamped";
        Bound = Fixture, "wheel: damper bound side";
        BoundClamp = Fixture, "wheel: bound speed clamped";
        LoadNegative = Fixture, "wheel: load below 0 (0)";
        AntiRollFrontNegative = Fixture, "anti-roll front: d < 0";
        AntiRollRearNegative = Fixture, "anti-roll rear: d < 0";
        JackTimer = NoFixture, "pit jack: timer >= 2";
        JackDown = NoFixture, "pit jack: mode 0";
        JackHeld = NoFixture, "pit jack: mode 2 (held)";
        JackRising = NoFixture, "pit jack: mode 1 (rising)";
        HoldTaken = NoFixture, "hold above ground: taken";
        HoldAbove = NoFixture, "hold above ground: car above (not taken)";
        HoldNotTaken = NoFixture, "pit jack: hold not taken (body step)";
        HoldTurn = NoFixture, "pit jack: mode 2 turn to the box";
        HoldTurnStep = NoFixture, "pit jack turn: step";
        JackTurnOtherDt = NoFixture, "pit jack turn: scratch +0 holds another car's dt (the quirk of SuspensionInputs::jack_turn_dt)";
        HoldTurnSnap = NoFixture, "pit jack turn: snap";
        HoldTurnStepBack = NoFixture, "pit jack turn: step back";
        HoldTurnAligned = NoFixture, "pit jack turn: aligned";
        HoldTurnNoPitLane = NoFixture, "pit jack turn on a course with no pit lane (GT2 reads a null line pointer: kernel RAM; typed: no turn; the tick bridge runs GT2's tick)";
        PitchRateReversal = Fixture, "pitch rate: damper reversal (0)";
        PitchRateClampPlus = NoFixture, "pitch rate clamped +";
        PitchRateClampMinus = NoFixture, "pitch rate clamped -";
        PitchClampMinus = NoFixture, "pitch clamped -512";
        PitchClampPlus = NoFixture, "pitch clamped +512";
        RollRateReversal = Fixture, "roll rate: damper reversal (0)";
        RollRateClampPlus = NoFixture, "roll rate clamped +";
        RollRateClampMinus = NoFixture, "roll rate clamped -";
        RollClampMinus = NoFixture, "roll clamped -512";
        RollClampPlus = NoFixture, "roll clamped +512";
        AirborneSet = Fixture, "airborne set";
        AirborneCleared = Fixture, "airborne cleared";
        AirborneHeld = Fixture, "airborne held";
        Grounded = Fixture, "grounded";
        VerticalReversal = Fixture, "heave: damper reversal (vertical velocity 0)";
        CorrectionPass = Fixture, "correction pass (bottomed)";
        SecondPassBottomed = Fixture, "correction: still bottomed";
        SecondPassClear = Fixture, "correction: clear";
        RollRightLower = Fixture, "correction roll: R < L";
        RollLeftLower = Fixture, "correction roll: L < R";
        RollEven = NoFixture, "correction roll: L == R != 0";
        RollNone = NoFixture, "correction roll: none";
        PitchRearLower = Fixture, "correction pitch: rear < front";
        PitchFrontLower = Fixture, "correction pitch: front < rear";
        PitchEven = Fixture, "correction pitch: equal != 0";
        PitchNone = Fixture, "correction pitch: none";
        FloorPositive = Fixture, "velocity floor: s > 0 (0)";
        FloorRaised = Fixture, "velocity floor raised the vertical velocity";
        FloorKept = Fixture, "velocity floor kept";
        BasisNegativeSum = Fixture, "basis: a negative rounded sum";
        SpeedReverse = NoFixture, "ground speed: reverse (|speed|)";
        PatchFast = Fixture, "patch speed > 100 km/h (blend 1)";
        PatchBlend = Fixture, "patch blend";
        SpinFromPatch = Fixture, "rolling: wheel driven by the patch";
        SpinSkipped = Fixture, "rolling: wheel skipped (flag)";
        AxleFromWheels = Fixture, "rolling: axle speed from its wheels";
        AxleUndriven = Fixture, "rolling: axle speed (no differential)";
        AxleSkipped = Fixture, "rolling: axle skipped";
        AngleWrapDown = Fixture, "spin angle wrapped down";
        AngleWrapUp = NoFixture, "spin angle wrapped up";
    }
}

/// T10: the road probe's results.
pub mod probe {
    crate::branch_marks! {
        system = "probe";
        NoFace = NoFixture, "probe: no face under the wheel (height kept, bump 0)";
        PitZone = NoFixture, "probe: a pit-lane face";
        OutOfBounds = NoFixture, "probe: out of bounds (stored as 5)";
        Bump = Fixture, "probe: a surface bump";
        BumpSpeedScaled = Fixture, "probe: bump scaled by the speed factor (off-road surface)";
        CutChecked = NoFixture, "course cut: checked (player, kinds 3 / 6, no penalty yet)";
        CutOutOfBounds = NoFixture, "course cut: four wheels out of bounds";
        CutOffRoad = NoFixture, "course cut: off the road (pit lane inside the cut range, or a licence's four wheels off)";
        CutPenalty = NoFixture, "course cut: penalty raised";
    }
}

/// T9: walls, car contacts, proximity and slipstream.
pub mod collisions {
    crate::branch_marks! {
        system = "collisions";
        WallHit = Fixture, "wall: a corner hit a wall";
        SlideAway = NoFixture, "wall slide: moving away from the wall (kept)";
        Slide = Fixture, "wall slide: set";
        SlideSlow = NoFixture, "wall slide: slow (0)";
        WallVertical = NoFixture, "wall response: vertical velocity scaled (above 1.0)";
        WallImpact = Fixture, "wall response: impact (speed >= 2277)";
        WallScrape = Fixture, "wall response: scrape level raised (speed loss)";
        Misaligned = NoFixture, "wall: damage class 2 misaligns the hit corner's wheel";
        PairCrossing = Fixture, "pair contact: a corner crossed into the box";
        Impulse = Fixture, "pair impulse and push-out";
        PushWallA = NoFixture, "push-out: car a hit a wall (b keeps the rest)";
        PushWallB = NoFixture, "push-out: car b hit a wall (a keeps the rest)";
        SidePushTouch = Fixture, "side push: corners inside the box";
        SidePush = Fixture, "side push: applied";
        PairNear = Fixture, "pair step: within range";
        PairZones = Fixture, "pair step: proximity zones";
        AlertClose = Fixture, "closing alert: fast closing (4096)";
        AlertSoon = Fixture, "closing alert: under 3 s (2048)";
        AlertNear = Fixture, "closing alert: under 2 m (1024)";
        Draft = Fixture, "slipstream input raised";
        HardHit = NoFixture, "licence hard-hit penalty (damage class 1)";
    }
}

/// T14 render transform, smoke spawn and rumble words.
pub mod render {
    crate::branch_marks! {
        system = "render";
        T14Kind6 = NoFixture, "render: race kind 6, car 0 (and car 1 of two) only";
        SmokeSpawned = Fixture, "smoke: a wheel's intensity >= 128 spawns a puff";
        SmokePoolFull = NoFixture, "smoke: the pool is full, the puff is dropped";
        SmokeNoPuffs = NoFixture, "smoke: fewer than 2 fields a frame (60 ticks/s), no puffs";
        RumbleWords = Fixture, "rumble: a player car's levels into its pad words";
        RumbleOff = Fixture, "rumble: words zeroed (vibration off or the car finished)";
        RumbleReplay = NoFixture, "rumble: a replay writes no words";
    }
}
