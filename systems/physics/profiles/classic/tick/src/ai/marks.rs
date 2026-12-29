//! The classic AI's branch marks (CHARTER 7). Declared coverage is checked by gt2-fixtures' `ai_classic` test (every
//! AI call, race-state step and rubber band of the 05357 slice capture).

crate::branch_marks! {
    system = "ai";
    // ---- driver entry (800384EC)
    OneSpeedBox = NoFixture, "driver: 1-speed box (its clutch request 8002F978: `Race::slow_cars`)";
    HoldGrid = Fixture, "driver: race hold (grid): rev the engine";
    HoldPitTimer = NoFixture, "driver: pit timer hold (in the box)";
    HoldRevMatch = Fixture, "hold: rev-match in the last 0.4 s";
    ParkedControls = NoFixture, "driver: parked (state 7): controls cleared";
    ClutchBeforeLaunch = Fixture, "driver: clutch request before the launch (clutch phase 0)";
    ClutchStall = NoFixture, "driver: clutch out below idle";
    PlayerAutoDriven = Fixture, "controls: the player's car driven by the AI (not racing, no pit timer)";
    // ---- line follower (800377E0)
    StopState = NoFixture, "follower: race state 6 (stop): brake to a standstill";
    FinishStop = NoFixture, "follower: race state 5 (finish stop)";
    Parked = NoFixture, "finish stop: standstill reached, parked (state 7)";
    StateRacing = Fixture, "follower: racing";
    StateCoolDown = Fixture, "follower: cool-down lap";
    StatePit = NoFixture, "follower: pit states 2..4";
    StateOther = NoFixture, "follower: another race state";
    Launch = Fixture, "follower: the launch (straight mode, first 3 s of clock)";
    RecoveryNormal = Fixture, "recovery: normal";
    RecoveryRecover = NoFixture, "recovery: recovering toward the line";
    RecoveryReverse = NoFixture, "recovery: reversing";
    Drive = Fixture, "drive direction: forward";
    Reverse = NoFixture, "drive direction: reverse";
    BrakeToStop = NoFixture, "drive direction: brake to a stop";
    Coast = NoFixture, "drive direction: coast";
    SteerNotDriving = NoFixture, "steering: not driving forward (heading error only)";
    PursuitSlowHeading = NoFixture, "steering: below 5 km/h the heading is the direction";
    SteerLimit = Fixture, "steering: over the car's limit";
    SteerBackward = NoFixture, "steering: moving backward (inverted)";
    SteerLimitLift = Fixture, "steering over the limit: throttle cut / brake added";
    // ---- line speed (800363E8, 800358F4, 80035B14, 800362EC)
    NodeWrapAtLapLine = Fixture, "nodes: past the last node, wrapped at the lap line";
    NodeKindOther = NoFixture, "nodes: a node kind above 2 (no target speed)";
    NodePastEnd = NoFixture, "nodes: GT2 reads one node past the line's end";
    BrakePoint = Fixture, "line speed: braking distance reaches the next node (braking mode)";
    BrakeMargin = NoFixture, "line speed: brake margin above 1 (lift before the brake point)";
    CornerSpeedWorn = NoFixture, "corner speed: tire wear scales the grip";
    BankedLeft = Fixture, "corner speed: banked corner (positive radius)";
    BankedRight = Fixture, "corner speed: banked corner (negative radius)";
    CornerSpeedFloor = NoFixture, "corner speed: at least 20 km/h";
    CornerSpeedTop = NoFixture, "corner speed: capped at the top speed estimate";
    SurfaceOutOfRange = NoFixture, "corner speed / braking: node surface outside 0..7 (GT2 reads past the grip table)";
    // ---- target point (800374E4, 80035D14, 8003610C, 80035BF4)
    TargetPointPushed = NoFixture, "target point: closer than 5 m, pushed 1 m further";
    TargetPointMiss = NoFixture, "target point: the line search missed (GT2 keeps the last point)";
    PointOnArc = Fixture, "line point: on an arc";
    SegmentMissed = NoFixture, "line search: no segment found";
    PitPointOutside = NoFixture, "pit lane point: outside the pit lane";
    // ---- speed modes
    LinePitLane = NoFixture, "speed: on the pit lane (20 km/h)";
    PitLineApproach = NoFixture, "speed: pit line, approach (at most 102 km/h)";
    PitLineEntry = NoFixture, "speed: pit line, entry (79 km/h, braking)";
    PitLineSlow = NoFixture, "speed: pit line, slow part (79 km/h)";
    PitLineExit = NoFixture, "speed: pit line, exit";
    OnMainLine = Fixture, "on the main line";
    OnPassingLine = Fixture, "on a passing line";
    OnOtherLine = NoFixture, "on another line";
    ModeStraight = Fixture, "mode: straight (full throttle)";
    ModeArc = Fixture, "mode: arc (speed control)";
    ModeBraking = Fixture, "mode: braking";
    ModeBrakingInArc = Fixture, "mode: braking in an arc";
    ModeOther = NoFixture, "mode: another value (no throttle)";
    // ---- racecraft (line changes)
    Alert1024 = Fixture, "closing alert 1024";
    Alert2048 = Fixture, "closing alert 2048";
    Alert4096 = Fixture, "closing alert 4096";
    AlertOther = NoFixture, "closing alert: another value";
    AlertLift = Fixture, "closing alert: lift (no free passing line)";
    PassingSwitch = Fixture, "racecraft: switch to a passing line";
    BackToMain = Fixture, "racecraft: nobody near, back to the main line";
    AwayFromSide = Fixture, "racecraft: a car alongside, the line away from it";
    PitEntryHalve = NoFixture, "pit line: cars alongside, throttle halved";
    NoSideSelector = Fixture, "racecraft: the course has no side selector line";
    FallbackNextLine = NoFixture, "fallback: the row's first line is missing, the next one taken";
    FallbackRowEnded = NoFixture, "fallback: the row ended (no line)";
    SwitchToMain = Fixture, "line switch: to the main line";
    SwitchToPassing = Fixture, "line switch: to a passing line";
    SwitchToPit = NoFixture, "line switch: to the pit line or lane";
    SwitchOther = NoFixture, "line switch: to another line";
    // ---- race state and pit (80036C50, 8003692C)
    FinishLineReset = Fixture, "finish: the player was racing (line reset)";
    FinishLinePit = NoFixture, "finish: a car in the pit states (back to the main line)";
    FinishLineStop = NoFixture, "finish: finish stop (the main line)";
    NoPitLaneStep = NoFixture, "pit step: the course has no pit lane (no step)";
    FinishLinesNoPitLane = NoFixture, "finish on a course without a pit lane: the line part still runs (Machine Test, licence)";
    NoPitLine = NoFixture, "set state: no pit line (no change)";
    NoPitLane = NoFixture, "set state: no pit lane or already on it (no change)";
    SetStateLineReset = NoFixture, "set state: the player racing again (line reset)";
    PitEnter = NoFixture, "race state: racing -> pit entry";
    PitToLane = NoFixture, "race state: pit entry -> pit lane";
    PitLaneToExit = NoFixture, "race state: pit lane -> pit exit";
    PitExitToRacing = NoFixture, "race state: pit exit -> racing";
    StateOtherChange = NoFixture, "race state: another change";
    PitBackward = NoFixture, "pit step: the car moved backward (player pit-exit test)";
    PitEntryAbandoned = NoFixture, "pit step: pit entry abandoned (last lap or nothing to change)";
    PlayerLeftPitEntry = NoFixture, "pit step: the player left the pit entry";
    NewTires = NoFixture, "pit step: new tires fitted";
    PitStop = NoFixture, "pit step: stop in the box (5 s)";
    PlayerLeftPitExit = NoFixture, "pit step: the player left the pit exit";
    FinishFromPit = NoFixture, "pit step: a finished car leaves the pit lane (finish applied)";
    PlayerEntersPit = NoFixture, "pit step: the player enters the pit lane";
    PitLaneWallRecovery = NoFixture, "pit step: an AI car hits a wall in the pit lane";
    PitRequestFolded = NoFixture, "race state: A9's retire check raised the pit request (folded at T12)";
    // ---- the pit's changes to the car and its HUD messages (80032E18, 800329C8, 800302B4)
    PitStopStart = NoFixture, "pit stop: the car stops in its box (80032E18: dynamic state cleared)";
    PitTireService = NoFixture, "pit stop: four new tires, misalignment repaired (800329C8)";
    MsgPitWork = NoFixture, "pit message 11: pit work (every tick of the stop's timer)";
    MsgBackwardWarning = NoFixture, "pit message 2: moving backward fast in the pit lane";
    MsgExitAhead = NoFixture, "pit message 12: backward over the pit exit node (pit exit)";
    MsgPitSkipped = NoFixture, "pit message 8: pit entry on the last lap (pit stop skipped)";
    MsgNoNeed = NoFixture, "pit message 9: pit entry with nothing to change";
    MsgTooFast = NoFixture, "pit message 7: too fast at the box (pit exit)";
    MsgSpeedLimit = NoFixture, "pit message 10: speed limited (pit entry; pit exit before its last part)";
    MsgClear = NoFixture, "pit message 0: the player left the pit entry or exit (message cleared)";
    MsgGo = NoFixture, "pit message 6: go (the player's pit exit, not the last lap)";
    MsgReady = NoFixture, "pit message 5: ready (pit exit's last part, the full-throttle flag set)";
    MsgFullThrottle = NoFixture, "pit message 4: full throttle (pit exit's last part)";
    // ---- rubber band (800421DC)
    BandPlayerRef = Fixture, "rubber band: every AI car against the player";
    BandNeighborRef = NoFixture, "rubber band: neighbor mode";
    BandTwoPlayer = NoFixture, "rubber band: two-player speed-up";
    BandFinishedSkipped = Fixture, "rubber band: a finished car keeps its scale";
    BandLapWrap = Fixture, "rubber band: the gap across the lap line";
    BandBehindFull = Fixture, "rubber band: behind, full speed-up";
    BandBehindRamp = Fixture, "rubber band: behind, ramping";
    BandBehindNone = Fixture, "rubber band: behind, inside the start";
    BandBehindPitLane = NoFixture, "rubber band: behind, in the pit lane (no speed-up)";
    BandAheadFull = Fixture, "rubber band: ahead, full slow-down";
    BandAheadRamp = Fixture, "rubber band: ahead, ramping";
    BandAheadNone = Fixture, "rubber band: ahead, inside the start";
    BandOff = NoFixture, "rubber band: that side's strength 0 (global scale only)";
}
