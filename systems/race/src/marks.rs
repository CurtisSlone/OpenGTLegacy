//! The race flow's branch marks (CHARTER section 7).
//!
//! Every branch of the typed race flow calls [`reach`] with its id. Each entry below says whether a captured fixture
//! runs through it (`Fixture`: the level-1 slice test, `gt2-fixtures`, reaches it) or not (`NoFixture`: read from the
//! code and the Python model only).
//!
//! Nothing is counted: `reach` is a
//! no-op.

crate::branch_marks! {
    system = "race_flow";
    // ---- clock (8003D114)
    ClockHeld = NoFixture, "clock: the race hold runs, no step (under the classic runner the stage's hold gate skips the clock first)";
    ClockWaitsForFirstLap = NoFixture, "clock: time trial (kind 6) waits for car 0's first lap line";
    ClockStep30 = Fixture, "clock: +100 units (30 Hz)";
    ClockStep60 = NoFixture, "clock: +50 units (the unseen 60 Hz path)";
    TimeLimitPassed = NoFixture, "clock: past the 2-hour limit of a 99-lap race";
    // ---- the penalty fold (T12's start)
    FoldOffCourse = NoFixture, "penalties: the course cut's counter folded (race kinds 3, 6; fixture: the refs2 cut rows, gt2-fixtures penalties)";
    FoldPenalty = NoFixture, "penalties: a course cut or hard hit flags the lap (fixture: the refs2 cut rows, gt2-fixtures penalties)";
    FoldPenaltyKept = NoFixture, "penalties: a second penalty in one tick (the first is kept)";
    HudPenalty = NoFixture, "HUD: the penalty banner (120 frames, the kind)";
    // ---- lap lines (8003C6B8)
    LineMovedBackward = Fixture, "lap lines: distance went down by less than half the course (moving backward)";
    LineBackwardFlagCleared = NoFixture, "lap lines: forward over the line after a backward crossing: flag cleared, no lap";
    LineFirstCrossing = Fixture, "lap lines: first crossing from the grid starts lap 1, no time";
    LineFirstCrossingTimed = NoFixture, "lap lines: first crossing timed (time-trial ghost clock flag)";
    LineFinishedCar = NoFixture, "lap lines: a finished car crosses the line (sector reset only)";
    LineLap = Fixture, "lap lines: a timed lap line";
    LineLicenceLap = NoFixture, "lap lines: licence lap (kind 3)";
    LineKind9KeepsLapState = NoFixture, "lap lines: Machine Test top speed (kind 9) keeps the penalty and top speed";
    LineBackwardOverLine = NoFixture, "lap lines: crossed the line backward (flag set)";
    MachineTestMark = NoFixture, "lap lines: Machine Test 400 m / 1000 m mark";
    SectorLine = Fixture, "sector lines: a split";
    SectorLineFinishedCar = NoFixture, "sector lines: a finished car passes a sector line (index only)";
    SectorLicence = NoFixture, "sector lines: licence split (kind 3)";
    LicenceHudSplit = NoFixture, "licence line not ending the test: the HUD split (80015510; BRIDGE-REST: S-1 demonstration in shadow)";
    SectorPointToPointFinish = NoFixture, "sector lines: the last sector line of a point-to-point course is the finish";
    SectorPastLastLine = Fixture, "sector lines: past the course's last sector line (GT2 reads the 0 word after the list)";
    // ---- wrong way (8003CDE8)
    WrongWayMessage = Fixture, "wrong way: fast backward, racing, no contact, not AI: message 1";
    WrongWaySlowClears = Fixture, "wrong way: slow backward: message 0";
    WrongWayKeep = Fixture, "wrong way: backward between the thresholds or blocked: message unchanged";
    WrongWayForward = Fixture, "wrong way: forward: flag cleared, message 0";
    // ---- sector boards (8003C4CC) and gaps (800155C4)
    BoardNewLap = Fixture, "boards: a car on a later lap starts the board";
    BoardAppend = Fixture, "boards: same lap, all entries shown: appended";
    BoardInsertSorted = Fixture, "boards: same lap, insertion by time among the new entries";
    BoardEarlierLap = NoFixture, "boards: an earlier lap (800156B0, licence boards; nothing in a race)";
    GapCar0 = Fixture, "gaps: race kinds 2 / 4 / 11, car 0's gap banner";
    GapTwoPlayer = NoFixture, "gaps: two-player, both cars' banners";
    GapNoBanner = Fixture, "gaps: an entry with no banner (AI car, other kinds)";
    // ---- lap record (8001555C -> 80013824) and splits (80015510 -> 8001374C)
    LapOverLimitIgnored = NoFixture, "lap record: a lap above the race's laps is ignored";
    LapNoLimitKinds = Fixture, "lap record: kinds 1 / 6 / 10 (no lap limit below 999)";
    LapNoLimitAt999 = NoFixture, "lap record: kinds 1 / 6 / 10 at lap 999 (ignored)";
    LapNoLimitPointToPoint = NoFixture, "lap record: kinds 1 / 6 / 10 on a point-to-point course (finish without a state)";
    LapFinishAtLimit = Fixture, "lap record: the lap that completes the race's laps finishes the car";
    LapFinishTimeLimit = NoFixture, "lap record: finished by the 2-hour limit";
    LapTablePlayer = Fixture, "lap table: a player car's lap recorded";
    LapTableDuplicate = NoFixture, "lap table: a lap equal to the laps recorded is ignored";
    LapTablePenalty = NoFixture, "lap table: a penalized lap is stored without time";
    LapTableShift = NoFixture, "lap table: the eleventh lap shifts the ten down";
    LapTableBest = Fixture, "lap table: a new best lap";
    LapTableCap = NoFixture, "lap table: laps recorded capped at 999";
    LapTableSecondPlayer = NoFixture, "lap table: player 2's table";
    LapReplayReference = NoFixture, "lap record in a replay: the HUD reference is the session's best lap";
    LapTimeTrialReference = NoFixture, "lap record, time trial (kind 6): HUD reference and the session best lap";
    ResultTaken = Fixture, "result: the player's finish takes place and total time";
    PointsGiven = Fixture, "result: championship points for every car (kinds 2 / 11)";
    FinishSequenceStarts = Fixture, "result: the player's finish starts the finish sequence";
    FinishJingleStarts = Fixture, "result: the player's finish starts the jingle timer";
    SplitPlayerTable = Fixture, "split: stored in the player's current lap";
    SplitTimeTrial = NoFixture, "split, time trial (kind 6): the reference banner";
    // ---- finish state (80036A78)
    FinishCoolDown = Fixture, "finish: race state 1 (cool-down lap)";
    FinishStop = NoFixture, "finish: race state 5 (stop: point-to-point, licence, Machine Test, rally)";
    FinishInPit = NoFixture, "finish: a car in the pit keeps its state (the pit step finishes it later)";
    // ---- rank (80042514)
    RankFrozen = Fixture, "rank: a ranked finished car blocks the comparison";
    RankPass = Fixture, "rank: a car moves ahead";
    RankRanked = Fixture, "rank: a just-finished car becomes ranked (frozen)";
    // ---- frame (80015B64, 8002E4FC, 8002A080, 8002A6AC, 80029D18)
    PauseByStart = Fixture, "frame: Start pauses";
    PauseByLostPad = NoFixture, "frame: a lost pad pauses";
    PauseRefusedAfterFinish = Fixture, "frame: Start after the player's finish (no pause)";
    DemoEndsOnStart = NoFixture, "frame: Start in a demo / Replay Theater session ends the drive";
    HudToggle = Fixture, "frame: Select toggles the HUD";
    PauseMenuUp = NoFixture, "pause menu: cursor up";
    PauseMenuDown = Fixture, "pause menu: cursor down";
    PauseContinue = NoFixture, "pause menu: Continue";
    PauseExit = Fixture, "pause menu: Exit (exit code 2)";
    HoldCounts = Fixture, "frame: the race hold counts down";
    JingleTimerCounts = Fixture, "frame: the finish-jingle timer counts";
    CountdownBeep = Fixture, "countdown: a beep (3, 2, 1)";
    CountdownGo = Fixture, "countdown: GO and the race music";
    FinishSeqNoStops = NoFixture, "finish sequence: kinds 1 / 6 / 7 / 8 / 9 / 10 (no stop frames)";
    FinishSeqRace = Fixture, "finish sequence: kind 2 (stops at 315 / 441 / 567)";
    FinishSeqRally = NoFixture, "finish sequence: kind 11";
    FinishSeqLicence = NoFixture, "finish sequence: licence (kind 3)";
    FinishSeqOther = NoFixture, "finish sequence: other kinds (0, 4, 5, 12)";
    FinishSeqSkip = Fixture, "finish sequence: a skip button held (up to 3 steps a frame)";
    FinishSeqStopPress = Fixture, "finish sequence: a press at a stop frame";
    FinishSeqStopWait = Fixture, "finish sequence: waiting at a stop frame";
    FinishSeqEnds = Fixture, "finish sequence: the drive ends";
    ExitCodeEnds = Fixture, "frame: an exit code ends the drive (Exit, replay over, the port's Track Select)";
    // ---- results page (800599EC, resident 8005E6C0 / 8005DBD4 / 8005DC0C / 8005DB30)
    PayoutSingle = Fixture, "payout: single race";
    PayoutChampionshipRace = NoFixture, "payout: championship race";
    PayoutChampionshipWon = NoFixture, "payout: championship won (bonus)";
    CreditsClamped = NoFixture, "payout: credits clamped at 99,999,999 or 0";
    PrizeTotalOverflow = NoFixture, "payout: prize total past 100,000,000";
    BestPlaceWritten = NoFixture, "payout: the event's best place written (first or better)";
    BestPlaceKept = Fixture, "payout: the event's best place kept";
    PrizeCarWin = NoFixture, "payout: a single-race win draws a prize car";
    // ---- license checks (8003D5A4, 8003D36C / 8003D2C0)
    LicenceCheckDone = NoFixture, "licence: the test has ended, nothing changes";
    LicenceFailCut = NoFixture, "licence: a course cut fails the test (4)";
    LicenceFailHit = NoFixture, "licence: a hard hit fails the test (5)";
    LicenceCheckNotStop = NoFixture, "licence: no penalty, not a stop test";
    LicenceOvershoot = NoFixture, "licence: a wheel past the stop box (3)";
    LicenceShortOfBox = NoFixture, "licence: a wheel short of the stop box (waiting)";
    LicenceBoxMoving = NoFixture, "licence: in the box at 1 km/h or more (waiting)";
    LicenceStoppedOffRoad = NoFixture, "licence: stopped in the box with a wheel off the road (4)";
    LicenceStopPass = NoFixture, "licence: stopped in the box, the stop time";
    LicenceLapPass = NoFixture, "licence: the last lap line of a lap test";
    LicenceLapSplit = NoFixture, "licence: a lap line that does not end the test";
    LicenceSectorPass = NoFixture, "licence: the last sector line of a point-to-point test";
    LicenceSectorSplit = NoFixture, "licence: a sector line that does not end the test";
    LicencePassLapTable = NoFixture, "licence: a pass goes into the lap table as lap 1 (800156EC -> 8005E2D4; not in the 05357 slice: gt2-game licence_runs)";
    LicenceFinishSequence = NoFixture, "licence: the test's end starts the finish sequence and the jingle (800156EC: 8002A6A4, 80029C30; not in the 05357 slice: gt2-game licence_runs)";
}
