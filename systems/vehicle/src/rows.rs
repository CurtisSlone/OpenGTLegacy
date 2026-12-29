//! One car's GT2 rows: the row of each part kind GT2's builder reads for a set-up ([`PartRows`]), found in GT2's
//! tables by a set-up's part indices, and a presented car's own set ([`CarRowSet`]). A presented car is raced
//! from its own rows alone; GT2's tables are never appended to.

use ovol::models::records::gt2_rows::{self as r, CarRows};

/// A set-up's part indices: one row index per part slot, in the set-up's slot order ([`crate::KIND_ORDER`]).
pub type PartIndices = [u16; 27];

/// A part index with no row in its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingRow {
    /// The table's layout name.
    pub table: &'static str,
    pub index: u16,
}

impl std::fmt::Display for MissingRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the {} table has no row {}", self.table, self.index)
    }
}

impl std::error::Error for MissingRow {}

/// Row `index` of `table`, whose layout name is `name`.
pub fn row<'a, T>(table: &'a [T], name: &'static str, index: u16) -> Result<&'a T, MissingRow> {
    table.get(usize::from(index)).ok_or(MissingRow { table: name, index })
}

/// The rows of one set-up, one per part kind the builder reads (front and rear where GT2 has two).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartRows {
    pub brake: r::DbBrake,
    pub brake_controller: r::DbBrakeController,
    pub steer: r::DbSteer,
    pub chassis: r::DbChassis,
    pub engine: r::DbEngine,
    pub drivetrain: r::DbDrivetrain,
    pub gear: r::DbGear,
    pub suspension: r::DbSuspension,
    pub lsd: r::DbLsd,
    pub tires_front: r::DbTiresFront,
    pub tires_rear: r::DbTiresRear,
    /// Front, rear.
    pub tire_size: [r::DbTireSize; 2],
    pub compound: [r::DbTireCompound; 2],
    pub surface: r::DbTireForceVol,
    pub lightweight: r::DbLightweight,
    pub racing_modify: r::DbRacingModify,
    pub port_polish: r::DbPortPolish,
    pub engine_balance: r::DbEngineBalance,
    pub displacement: r::DbDisplacement,
    pub computer: r::DbComputer,
    pub na_tune: r::DbNaTune,
    pub turbo: r::DbTurboKit,
    pub flywheel: r::DbFlywheel,
    pub clutch: r::DbClutch,
    pub propeller_shaft: r::DbPropellerShaft,
    pub muffler: r::DbMuffler,
    pub intercooler: r::DbIntercooler,
    pub asc: r::DbAsc,
    pub tcs: r::DbTcs,
    pub wheel: r::DbWheel,
}

impl PartRows {
    /// Copies of the rows `parts` names in GT2's tables. The tire size and compound rows are the ones each
    /// axle's tire row names; the surface row is the one the front tire row names.
    pub fn resolve(db: &CarRows, parts: &PartIndices) -> Result<PartRows, MissingRow> {
        let [
            brake,
            brake_controller,
            steer,
            chassis,
            engine,
            drivetrain,
            gear,
            suspension,
            lsd,
            tires_front,
            tires_rear,
            lightweight,
            racing_modify,
            port_polish,
            engine_balance,
            displacement,
            computer,
            na_tune,
            turbo_kit,
            flywheel,
            clutch,
            propeller_shaft,
            muffler,
            intercooler,
            asc,
            tcs,
            wheel,
        ] = *parts;
        let tires_front = *row(&db.tires_front, "DbTiresFront", tires_front)?;
        let tires_rear = *row(&db.tires_rear, "DbTiresRear", tires_rear)?;
        Ok(PartRows {
            brake: *row(&db.brake, "DbBrake", brake)?,
            brake_controller: *row(&db.brake_controller, "DbBrakeController", brake_controller)?,
            steer: *row(&db.steer, "DbSteer", steer)?,
            chassis: *row(&db.chassis, "DbChassis", chassis)?,
            engine: *row(&db.engine, "DbEngine", engine)?,
            drivetrain: *row(&db.drivetrain, "DbDrivetrain", drivetrain)?,
            gear: *row(&db.gear, "DbGear", gear)?,
            suspension: *row(&db.suspension, "DbSuspension", suspension)?,
            lsd: *row(&db.lsd, "DbLsd", lsd)?,
            tire_size: [
                *row(&db.tire_size, "DbTireSize", tires_front.size)?,
                *row(&db.tire_size, "DbTireSize", tires_rear.size)?,
            ],
            compound: [
                *row(&db.tire_compound, "DbTireCompound", tires_front.compound)?,
                *row(&db.tire_compound, "DbTireCompound", tires_rear.compound)?,
            ],
            surface: *row(&db.tire_force_vol, "DbTireForceVol", tires_front.force_vol)?,
            tires_front,
            tires_rear,
            lightweight: *row(&db.lightweight, "DbLightweight", lightweight)?,
            racing_modify: *row(&db.racing_modify, "DbRacingModify", racing_modify)?,
            port_polish: *row(&db.port_polish, "DbPortPolish", port_polish)?,
            engine_balance: *row(&db.engine_balance, "DbEngineBalance", engine_balance)?,
            displacement: *row(&db.displacement, "DbDisplacement", displacement)?,
            computer: *row(&db.computer, "DbComputer", computer)?,
            na_tune: *row(&db.na_tune, "DbNaTune", na_tune)?,
            turbo: *row(&db.turbo_kit, "DbTurboKit", turbo_kit)?,
            flywheel: *row(&db.flywheel, "DbFlywheel", flywheel)?,
            clutch: *row(&db.clutch, "DbClutch", clutch)?,
            propeller_shaft: *row(&db.propeller_shaft, "DbPropellerShaft", propeller_shaft)?,
            muffler: *row(&db.muffler, "DbMuffler", muffler)?,
            intercooler: *row(&db.intercooler, "DbIntercooler", intercooler)?,
            asc: *row(&db.asc, "DbAsc", asc)?,
            tcs: *row(&db.tcs, "DbTcs", tcs)?,
            wheel: *row(&db.wheel, "DbWheel", wheel)?,
        })
    }
}

/// A car row's stock part indices, in the set-up's slot order.
pub fn stock_parts(c: &r::DbCar) -> PartIndices {
    [
        c.part_brake,
        c.part_brake_controller,
        c.part_steer,
        c.part_chassis,
        c.part_engine,
        c.part_drivetrain,
        c.part_gear,
        c.part_suspension,
        c.part_lsd,
        c.part_tires_front,
        c.part_tires_rear,
        c.part_lightweight,
        c.part_racing_modify,
        c.part_port_polish,
        c.part_engine_balance,
        c.part_displacement,
        c.part_computer,
        c.part_na_tune,
        c.part_turbo_kit,
        c.part_flywheel,
        c.part_clutch,
        c.part_propeller_shaft,
        c.part_muffler,
        c.part_intercooler,
        c.part_asc,
        c.part_tcs,
        c.part_wheel,
    ]
}

/// A presented car's own rows: its car row, the rows of its stock set-up, and what race start adds.
#[derive(Clone, Debug, PartialEq)]
pub struct CarRowSet {
    /// The car row (its code, maker and the race flag; the part indices are the donor's and unused).
    pub car: r::DbCar,
    /// The part rows GT2's builder reads.
    pub parts: PartRows,
    /// What race start changes on the spec beyond GT2's own init, if anything.
    pub race_start: Option<RaceStart>,
}

/// Race start's changes to a presented car's spec after race init.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RaceStart {
    /// Kilograms added to the spec's weight.
    pub mass_add_kg: i32,
    /// The unsprung mass bytes (x4 kg) per axle, front and rear, replacing GT2's constant 40.
    pub unsprung_x4: Option<[u8; 2]>,
}

impl CarRowSet {
    /// A GT2 car's row and copies of its stock rows (the car row's part indices).
    pub fn stock_of(db: &CarRows, c: &r::DbCar) -> Result<CarRowSet, String> {
        Ok(CarRowSet {
            car: *c,
            parts: PartRows::resolve(db, &stock_parts(c)).map_err(|e| e.to_string())?,
            race_start: None,
        })
    }

    /// A donor's stock rows as a presented car's own: the car row takes the code `own`, and the race flag
    /// when `race` gives one (None: the donor's stays).
    pub fn of_donor(db: &CarRows, donor: &r::DbCar, own: u32, race: Option<bool>) -> Result<CarRowSet, String> {
        let mut set = CarRowSet::stock_of(db, donor)?;
        set.car.id = own;
        if let Some(race) = race {
            set.car.upgrades_flag = u8::from(race);
        }
        Ok(set)
    }
}
