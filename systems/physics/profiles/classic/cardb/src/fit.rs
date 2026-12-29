//! Fitting parts to a GT2 car's tune: the set-up a car gets when it enters the garage (`80016FEC`) and GT2's
//! part fit (`8005E9D0`, which its shop's `80017D6C` and CHANGE PARTS run): the part's row into its slot, that
//! part's default settings, the NA tune and turbo kit taking each other's place, an adjustable gearbox's ratios
//! filled. Settings of other parts stay.
//! Who owns what and what may be bought is the game's (`game::garage::shop`).

use ovol::models::records::gt2_rows::{CarRows, DbCar};

use super::build::{self, BuildError};
use super::gearbox::{GearFillTable, gear_fill_array};
use super::shop::{Item, ShopKind, item_row, own_row, row_stage};
use super::tune::{FrontRear, PartKind, SetupFlags, Tune};
use vehicle::rows::row;

/// The bodies a racing modification can have: stages 1 to 4 of the car's own rows.
pub const RACING_BODIES: std::ops::RangeInclusive<u8> = 1..=4;

/// Why a part did not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FitError {
    /// The car has no row of that stage.
    NoSuchStage { kind: &'static str, stage: u8 },
    Build(BuildError),
}

impl From<BuildError> for FitError {
    fn from(e: BuildError) -> Self {
        FitError::Build(e)
    }
}

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FitError::NoSuchStage { kind, stage } => write!(f, "the car has no {kind} stage {stage}"),
            FitError::Build(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FitError {}

/// One GT2 car's parts: its row, GT2's part tables and the gearbox fill's table.
#[derive(Clone, Copy)]
pub struct Fitter<'a> {
    db: &'a CarRows,
    fill: &'a GearFillTable,
    car: &'a DbCar,
}

impl<'a> Fitter<'a> {
    pub fn new(db: &'a CarRows, fill: &'a GearFillTable, car: u32) -> Result<Fitter<'a>, BuildError> {
        Ok(Fitter {
            db,
            fill,
            car: build::car_row(db, car)?,
        })
    }

    /// GT2's part tables.
    pub fn rows(&self) -> &'a CarRows {
        self.db
    }

    pub fn fill_table(&self) -> &'a GearFillTable {
        self.fill
    }

    /// The set-up the car has when it enters the garage (`80016FEC`): stock, an adjustable gearbox's ratios filled
    /// and held (the race keeps them), then the write-back.
    pub fn garage_setup(&self) -> Result<Tune, BuildError> {
        let mut t = build::stock_setup(self.db, self.car)?;
        if self.adjustable(&t)? {
            // the words past the gear count: 0xFFFF, the earlier port's choice (GT2 leaves stack bytes there,
            // none read)
            self.refill(&mut t, Some(0xFFFF))?;
        }
        t.write_back.flags.0 |= SetupFlags::GT_MODE | SetupFlags::RATIOS_HELD;
        let (_, wb) = build::race_spec(self.db, &t)?;
        wb.apply(&mut t);
        Ok(t)
    }

    /// The row of a slot's stage on this car (GT2's stage tables, `80015428`): stage 0 the car's stock part (when it
    /// is a stage 0 row; tires always), the racing modification's bodies the car's own rows, else the shop item's.
    pub fn row_of(&self, kind: &ShopKind, slot: PartKind, stage: u8) -> Option<u16> {
        if stage == 0 {
            let stock = build::stock_parts(self.car).get(slot);
            let tires = matches!(slot, PartKind::TiresFront | PartKind::TiresRear);
            return (tires || row_stage(self.db, slot, stock) == Some(0)).then_some(stock);
        }
        if slot == PartKind::RacingModify {
            return RACING_BODIES
                .contains(&stage)
                .then(|| own_row(self.db, self.car.id, slot, stage))
                .flatten();
        }
        item_row(self.db, self.car.id, Item::of(kind.id, stage)?)
    }

    /// The stage fitted in a kind's slot (the front one for tires): the fitted row's own stage.
    pub fn fitted(&self, kind: &ShopKind, t: &Tune) -> Option<u8> {
        row_stage(self.db, kind.slot, t.parts.get(kind.slot))
    }

    /// The body code of the racing modification fitted, when one is.
    pub fn racing_body(&self, t: &Tune) -> Option<u32> {
        let r = self
            .db
            .racing_modify
            .get(usize::from(t.parts.get(PartKind::RacingModify)))?;
        (r.stage > 0).then(|| u32::from_ne_bytes(r.body_id.to_ne_bytes()))
    }

    /// Fits stage `stage` of `kind` (0: the stock part back). `t` changes only when the whole fit worked.
    pub fn fit(&self, t: &mut Tune, kind: &ShopKind, stage: u8) -> Result<(), FitError> {
        let mut n = *t;
        let slots: &[PartKind] = match kind.slot {
            PartKind::TiresFront => &[PartKind::TiresFront, PartKind::TiresRear],
            _ => std::slice::from_ref(&kind.slot),
        };
        for &slot in slots {
            let index = self
                .row_of(kind, slot, stage)
                .ok_or(FitError::NoSuchStage { kind: kind.id, stage })?;
            self.fit_row(&mut n, slot, index)?;
        }
        *t = n;
        Ok(())
    }

    /// `8005E9D0` with a row index.
    fn fit_row(&self, t: &mut Tune, slot: PartKind, index: u16) -> Result<(), BuildError> {
        let db = self.db;
        let stock = |slot: PartKind| {
            let i = build::stock_parts(self.car).get(slot);
            (row_stage(db, slot, i) == Some(0)).then_some(i)
        };
        // an NA tune takes the turbo kit and the intercooler off, a turbo kit the NA tune
        if slot == PartKind::NaTune
            && let (Some(turbo), Some(cooler)) = (stock(PartKind::TurboKit), stock(PartKind::Intercooler))
        {
            t.parts.set(PartKind::TurboKit, turbo);
            build::turbo_defaults(&mut t.settings, row(&db.turbo_kit, "DbTurboKit", turbo)?);
            t.parts.set(PartKind::Intercooler, cooler);
        }
        if slot == PartKind::TurboKit
            && let Some(na) = stock(PartKind::NaTune)
        {
            t.parts.set(PartKind::NaTune, na);
        }
        t.parts.set(slot, index);
        let s = &mut t.settings;
        match slot {
            PartKind::Suspension => {
                s.toe = FrontRear::new(128, 128);
                build::suspension_defaults(s, row(&db.suspension, "DbSuspension", index)?);
            }
            PartKind::BrakeController => {
                build::brake_controller_defaults(s, row(&db.brake_controller, "DbBrakeController", index)?);
            }
            PartKind::Gear => {
                build::gear_defaults(s, row(&db.gear, "DbGear", index)?);
                if self.adjustable(t)? {
                    self.refill(t, None)?;
                }
            }
            PartKind::TurboKit => build::turbo_defaults(s, row(&db.turbo_kit, "DbTurboKit", index)?),
            PartKind::RacingModify => {
                build::racing_modify_defaults(s, row(&db.racing_modify, "DbRacingModify", index)?);
            }
            PartKind::Asc => s.asc = row(&db.asc, "DbAsc", index)?.default,
            PartKind::Tcs => s.tcs = row(&db.tcs, "DbTcs", index)?.default,
            PartKind::Lsd => build::lsd_defaults(s, row(&db.lsd, "DbLsd", index)?),
            _ => {}
        }
        Ok(())
    }

    fn adjustable(&self, t: &Tune) -> Result<bool, BuildError> {
        Ok(row(&self.db.gear, "DbGear", t.parts.get(PartKind::Gear))?.adjustable != 0)
    }

    /// `8005E84C`: the ratios filled from the auto level with the final drive and tires fitted, then the record of
    /// what they were filled for. `unused`: what the words past the gear count become (None: left as they were).
    fn refill(&self, t: &mut Tune, unused: Option<u16>) -> Result<(), BuildError> {
        let (spec, _) = build::race_spec(self.db, t)?;
        let ratios = gear_fill_array(&spec, i32::from(t.settings.auto_gear_level) * 10, self.fill);
        for (to, v) in t.settings.gear_ratios.iter_mut().zip(ratios) {
            match (v, unused) {
                // GT2 stores the low 16 bits
                (Some(v), _) => *to = v as u16,
                (None, Some(x)) => *to = x,
                (None, None) => {}
            }
        }
        t.write_back.fit_auto_level = t.settings.auto_gear_level;
        t.write_back.fit_final_drive = t.settings.final_drive;
        let (f, r) = (t.parts.get(PartKind::TiresFront), t.parts.get(PartKind::TiresRear));
        t.write_back.fit_tire_stage = FrontRear::new(
            u16::from(row(&self.db.tires_front, "DbTiresFront", f)?.stage),
            u16::from(row(&self.db.tires_rear, "DbTiresRear", r)?.stage),
        );
        Ok(())
    }
}
