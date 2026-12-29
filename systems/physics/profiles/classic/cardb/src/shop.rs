//! GT2's shop items on the car rows: the 50 items (ids
//! 0..49, the order of GT2's shop strings), the part kind and stage each one is, the set-up slot it fits
//! (`8001706C`) and the row it finds for a car (`80076480`). Which items a car is offered and at what price is the
//! content's (`Car.tuning`, written by the install from the same lookup); this is the fitting side.

use ovol::models::records::gt2_rows::CarRows;

use super::ids::CarId;
use super::tune::PartKind;

/// The number of shop items.
pub const ITEM_COUNT: u8 = 50;

/// A part kind the shop sells: its `PartKinds` id, the set-up slot it fits, and its items (the first id; one item a
/// stage, from stage 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShopKind {
    pub id: &'static str,
    /// Tires: the front slot; a fit puts the same row in the rear slot too.
    pub slot: PartKind,
    pub first: u8,
    pub stages: u8,
    /// Fitted when bought and never taken off (MCI 249).
    pub permanent: bool,
}

const fn kind(id: &'static str, slot: PartKind, first: u8, stages: u8) -> ShopKind {
    ShopKind {
        id,
        slot,
        first,
        stages,
        permanent: false,
    }
}

const fn for_good(k: ShopKind) -> ShopKind {
    ShopKind { permanent: true, ..k }
}

/// The kinds, in item order.
pub const KINDS: [ShopKind; 21] = [
    kind("asc", PartKind::Asc, 0, 1),
    kind("brakes", PartKind::Brake, 1, 1),
    kind("brake_controller", PartKind::BrakeController, 2, 1),
    kind("clutch", PartKind::Clutch, 3, 3),
    kind("computer", PartKind::Computer, 6, 1),
    for_good(kind("displacement", PartKind::Displacement, 7, 2)),
    for_good(kind("engine_balance", PartKind::EngineBalance, 9, 1)),
    kind("flywheel", PartKind::Flywheel, 10, 3),
    kind("transmission", PartKind::Gear, 13, 3),
    kind("intercooler", PartKind::Intercooler, 16, 2),
    for_good(kind("weight_reduction", PartKind::Lightweight, 18, 3)),
    kind("lsd", PartKind::Lsd, 21, 5),
    kind("muffler", PartKind::Muffler, 26, 3),
    kind("na_tune", PartKind::NaTune, 29, 3),
    for_good(kind("port_polish", PartKind::PortPolish, 32, 1)),
    kind("driveshaft", PartKind::PropellerShaft, 33, 1),
    for_good(kind("racing_modification", PartKind::RacingModify, 34, 1)),
    kind("suspension", PartKind::Suspension, 35, 3),
    kind("tcs", PartKind::Tcs, 38, 1),
    // stages: sports, hard, medium, soft, super soft, simulation, dirt
    kind("tires", PartKind::TiresFront, 39, 7),
    kind("turbo", PartKind::TurboKit, 46, 4),
];

/// The stage of the dirt tires, of kind `tires`.
pub const DIRT_TIRES: u8 = 7;

/// The kind named `id`.
pub fn kind_of(id: &str) -> Option<&'static ShopKind> {
    KINDS.iter().find(|k| k.id == id)
}

/// A shop item (0..49).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Item(u8);

impl Item {
    /// The weight reduction's stages, which the shop sells in order, and the racing modification after them.
    pub const WEIGHT: [Item; 3] = [Item(18), Item(19), Item(20)];
    pub const RACING_MODIFICATION: Item = Item(34);

    pub fn new(id: u8) -> Option<Item> {
        (id < ITEM_COUNT).then_some(Item(id))
    }

    /// The item of a part kind and stage (1..).
    pub fn of(kind: &str, stage: u8) -> Option<Item> {
        let k = kind_of(kind)?;
        (1..=k.stages).contains(&stage).then(|| Item(k.first + stage - 1))
    }

    pub fn all() -> impl Iterator<Item = Item> {
        (0..ITEM_COUNT).map(Item)
    }

    pub fn id(self) -> u8 {
        self.0
    }

    /// The item's bit in GT2's owned mask (the garage car's +0x9A).
    pub fn bit(self) -> u64 {
        1 << self.0
    }

    pub fn kind(self) -> &'static ShopKind {
        // the kinds cover 0..49 with no gap (the test); the first kind is never reached as a fallback
        KINDS
            .iter()
            .rev()
            .find(|k| k.first <= self.0)
            .unwrap_or(&KINDS[0])
    }

    pub fn stage(self) -> u8 {
        self.0 - self.kind().first + 1
    }

    /// The item the shop wants owned first (`80017B40`).
    pub fn needs(self) -> Option<Item> {
        match self.0 {
            19 => Some(Item(18)),
            20 => Some(Item(19)),
            34 => Some(Item(20)),
            _ => None,
        }
    }
}

/// What the lookup reads of a row.
struct Head {
    owner: u32,
    stage: u8,
    price: u32,
}

/// Runs `$f` on the table of shop slot `$slot` (each row as a [`Head`]).
macro_rules! on_table {
    ($db:expr, $slot:expr, $f:ident ( $($a:expr),* )) => {{
        macro_rules! t {
            ($t:ident) => {
                $f(&$db.$t, |r| Head { owner: r.owner, stage: r.stage, price: r.price }, $($a),*)
            };
        }
        match $slot {
            PartKind::Asc => t!(asc),
            PartKind::Brake => t!(brake),
            PartKind::BrakeController => t!(brake_controller),
            PartKind::Clutch => t!(clutch),
            PartKind::Computer => t!(computer),
            PartKind::Displacement => t!(displacement),
            PartKind::EngineBalance => t!(engine_balance),
            PartKind::Flywheel => t!(flywheel),
            PartKind::Gear => t!(gear),
            PartKind::Intercooler => t!(intercooler),
            PartKind::Lightweight => t!(lightweight),
            PartKind::Lsd => t!(lsd),
            PartKind::Muffler => t!(muffler),
            PartKind::NaTune => t!(na_tune),
            PartKind::PortPolish => t!(port_polish),
            PartKind::PropellerShaft => t!(propeller_shaft),
            PartKind::RacingModify => t!(racing_modify),
            PartKind::Suspension => t!(suspension),
            PartKind::Tcs => t!(tcs),
            PartKind::TiresFront => t!(tires_front),
            PartKind::TurboKit => t!(turbo_kit),
            _ => None,
        }
    }};
}

/// `80076658`: the first row of `car` with stage `stage` whose price's low byte is set. The tables are sorted by
/// owner, so GT2's binary search and walk give this row.
fn find<T>(t: &[T], head: impl Fn(&T) -> Head, car: u32, stage: u8) -> Option<u16> {
    let first = t.partition_point(|r| head(r).owner < car);
    t[first..]
        .iter()
        .map(head)
        .take_while(|h| h.owner == car)
        .position(|h| h.stage == stage && h.price & 0xFF != 0)
        .and_then(|i| u16::try_from(first + i).ok())
}

fn stage_at<T>(t: &[T], head: impl Fn(&T) -> Head, i: u16) -> Option<u8> {
    t.get(usize::from(i)).map(|r| head(r).stage)
}

/// The row of `car`'s own of a shop slot and stage (`80076410` for the racing modification's bodies).
pub fn own_row(db: &CarRows, car: u32, slot: PartKind, stage: u8) -> Option<u16> {
    on_table!(db, slot, find(car, stage))
}

/// `80076480`: the row item `item` fits on `car`: the car's own of that stage with a price, else the generic car
/// `00000`'s. None: the car cannot fit it.
pub fn item_row(db: &CarRows, car: u32, item: Item) -> Option<u16> {
    let (slot, stage) = (item.kind().slot, item.stage());
    own_row(db, car, slot, stage).or_else(|| own_row(db, CarId::GENERIC.0, slot, stage))
}

/// The stage of row `index` in a slot's table (the front tires' stage answers for the rear slot's own table too).
pub fn row_stage(db: &CarRows, slot: PartKind, index: u16) -> Option<u8> {
    if slot == PartKind::TiresRear {
        return db.tires_rear.get(usize::from(index)).map(|r| r.stage);
    }
    on_table!(db, slot, stage_at(index))
}

/// The shop items a car comes with (`8001781C`): a race car has every tire it can fit; other cars none.
pub fn included(db: &CarRows, car: &ovol::models::records::gt2_rows::DbCar) -> Vec<Item> {
    if car.upgrades_flag == 0 {
        return Vec::new();
    }
    Item::all()
        .filter(|i| i.kind().slot == PartKind::TiresFront && item_row(db, car.id, *i).is_some())
        .collect()
}

#[cfg(test)]
mod tests;
