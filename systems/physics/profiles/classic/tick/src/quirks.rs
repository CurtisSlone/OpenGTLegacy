//! GT2 behaviors the classic strategy reproduces **on purpose**, by name. Each was found by
//! an inventory and is exact in the captures; classic keeps it so the game's recordings replay EXACT, and each one
//! names what modern does instead.

/// A named classic quirk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClassicQuirk {
    /// K3 (H2): the rolling wheel step (F6) uses the last car's dt for every car (the scratch word the time-step
    /// loop leaves). Classic: `LastCarDt`. Modern: each car's own dt.
    WheelSpinUsesLastCarDt,
    /// H9: the sound uses the camera-distance order computed by the draw pass from the previous tick's poses.
    /// Classic: frame step order. Modern: view set-up before the sound.
    SoundUsesPreviousDrawOrder,
    /// The picture shows the previous tick (the draw runs at the top of the next frame). Classic: frame order.
    /// Modern: render after the ticks of the frame.
    PictureShowsPreviousTick,
    /// H7: car-to-car impulses weigh cars by time scale, not mass (the review decision keeps it in both
    /// strategies: ROADMAP "Review decision").
    ContactWeightsByTimeScale,
    /// R1: the result and every car's points are taken at the player's finish. A race rule: kept
    /// in both strategies (CHARTER 8, race rules identical).
    ResultAtPlayerFinish,
    /// R3: lap 1 of a standing start is timed from GO (grid run included). A race rule: kept.
    Lap1TimedFromGo,
    /// R6: the clock runs one frame before GO. Kept.
    ClockOneFrameBeforeGo,
    /// L5 (H16): the opponent draw depends on load timing (the VBlank total at the draw). Classic oracle: the seed
    /// comes from the recording. Modern: an explicit stored seed.
    OpponentDrawFollowsLoadTiming,
    /// C2: the last recorded replay tick is never played back (zero input). Only matters for the classic oracle.
    LastReplayTickNotPlayed,
    /// A9's brake-side force sum (`80039F74`, the forward speed's second half) takes wheel 0's lateral force for
    /// every wheel (`phys+1204` in each pass of the four-wheel loop): `sum -= sin(yaw_w) x F_lat[FL]`. Load-bearing:
    /// with each wheel's own force, 28,436 of 05357's 40,836 car-ticks change. Classic:
    /// `physics::classic::motion::brake_sum_lateral_force`. Modern: each wheel's own lateral force (a code slip,
    /// not a rule; proposal).
    BrakeSumReadsWheel0LateralForce,
}

impl ClassicQuirk {
    pub const ALL: [ClassicQuirk; 10] = [
        ClassicQuirk::WheelSpinUsesLastCarDt,
        ClassicQuirk::SoundUsesPreviousDrawOrder,
        ClassicQuirk::PictureShowsPreviousTick,
        ClassicQuirk::ContactWeightsByTimeScale,
        ClassicQuirk::ResultAtPlayerFinish,
        ClassicQuirk::Lap1TimedFromGo,
        ClassicQuirk::ClockOneFrameBeforeGo,
        ClassicQuirk::OpponentDrawFollowsLoadTiming,
        ClassicQuirk::LastReplayTickNotPlayed,
        ClassicQuirk::BrakeSumReadsWheel0LateralForce,
    ];

    /// Whether the modern strategy keeps it (the review decision keeps GT2's behavior where it is a rule or feel;
    /// timing artifacts of the PS1 frame are dropped).
    pub const fn kept_in_modern(self) -> bool {
        matches!(
            self,
            ClassicQuirk::ContactWeightsByTimeScale
                | ClassicQuirk::ResultAtPlayerFinish
                | ClassicQuirk::Lap1TimedFromGo
                | ClassicQuirk::ClockOneFrameBeforeGo
        )
    }
}
