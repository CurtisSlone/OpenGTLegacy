//! The parts shop on the garage: what a car is
//! offered and at what price (the installed `Car.tuning` and `part-kinds`), GT2's buy checks in GT2's order (ovl4
//! `80017B40`), and fitting: a GT2 car's on GT2's tables (`cardb::fit`), another title's on its presented rows
//! (`cardb::own`). Rules only; the pages are GT Auto's ([`super::gtauto`]). A refused step changes nothing.
//!
//! Steps on the current car (the script's and the recording's `garage part ...`):
//!
//! ```text
//! garage part list                          the parts offered, with their prices and which are owned and fitted
//! garage part buy KIND STAGE [only] [body N]  bought and fitted (only: kept, not fitted); N: the racing
//!                                           modification's body, 1 to 4 (1 when not given)
//! garage part fit KIND STAGE                an owned part fitted
//! garage part stock KIND                    the stock part back (the fitted one stays owned)
//! ```

use std::path::PathBuf;
use std::sync::Arc;

use ovol::io::Ovol;
use ovol::models::container::{key::Key, kind::Kind};
use ovol::models::records::car::{Car, CarKind};
use ovol::models::records::gt2_rows::CarRows;
use ovol::models::records::meta::{PART_KINDS_ID, PartKinds};
use ovol::models::records::tuning::{Offered, PartOption};
use cardb::build::BuildError;
use cardb::fit::{FitError, Fitter, RACING_BODIES};
use cardb::race_spec::RaceSpec;
use cardb::settings::{Rows, Setting};
use cardb::shop::{self as items, Item, ShopKind};
use cardb::tune::{PartKind, Tune};
use cardb::{own, setup};

use career::parts::roll::{Today, roll_now};
use career::parts::stock::LADDER;
use career::parts::makers;
use career::parts::{Grade, Make, Totals};

use super::parts::{At, Origin, Part};
use super::{Garage, OwnedCar};
use crate::mixed::data::RALLY;
use crate::mixed::themes::Themes;

/// Why a shop step was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoCar,
    NotOffered(String),
    Credits {
        price: i64,
        held: i64,
    },
    Owned(String),
    /// This part first.
    Needs(String),
    NotOwned(String),
    /// Fitted for good: it cannot come off, or go on a second time.
    ForGood(String),
    /// The stock part is on already.
    Stock(String),
    /// A racing modification body the car does not have.
    NoBody(u8),
    /// An exclusive, and no car of this model line is owned.
    NotAnOwner(String),
    /// An exclusive goes only on cars of this model line.
    OtherLine(String),
    /// An exclusive needs this license.
    License(String),
    /// These stages of the same maker first ([`super::ladder`]).
    Stages { maker: String, stages: Vec<u8> },
    /// This part on its car stands on it ([`super::ladder`]).
    Held(String),
    /// The dealer has no more of an exclusive; new ones come in this many days.
    SoldOut(u32),
    /// The car as it is cannot have it on, in the page's words ([`super::kinds`]).
    Cannot(String),
    /// The fit failed, or the installed data is missing something.
    Data(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Refusal::*;
        match self {
            NoCar => write!(f, "no current car"),
            NotOffered(p) => write!(f, "{p} is not offered for this car"),
            Credits { price, held } => write!(f, "not enough credits: {price} Cr. needed, {held} Cr. held"),
            Owned(p) => write!(f, "{p} is owned already"),
            Needs(p) => write!(f, "{p} is needed first"),
            NotOwned(p) => write!(f, "{p} is not owned"),
            ForGood(p) => write!(f, "{p} is fitted for good"),
            Stock(p) => write!(f, "the stock {p} is fitted already"),
            NoBody(b) => write!(f, "this car has no racing modification body {b}"),
            NotAnOwner(l) => write!(f, "only for owners of a {l}"),
            OtherLine(l) => write!(f, "it fits only a {l}"),
            License(l) => write!(f, "the {l} license is needed"),
            SoldOut(n) => write!(f, "sold out, new ones in {n} days"),
            Stages { maker, stages } => write!(f, "needs {maker} stage {} first", super::ladder::stages_text(stages)),
            Held(p) => write!(f, "the {p} on its car needs it"),
            Cannot(e) | Data(e) => write!(f, "{e}"),
        }
    }
}

impl From<FitError> for Refusal {
    fn from(e: FitError) -> Self {
        Refusal::Data(e.to_string())
    }
}

impl From<BuildError> for Refusal {
    fn from(e: BuildError) -> Self {
        Refusal::Data(e.to_string())
    }
}

/// What to do with a part bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buy {
    /// Bought and fitted.
    Fit,
    /// Bought only. The parts that cannot come off are fitted all the same, as in GT2.
    Only,
}

/// One offered item of a car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub item: Item,
    pub price: u32,
}

/// The shop: the installed cars' offers, the kinds' names, and GT2's part tables to fit with.
pub struct Shop {
    roots: Vec<PathBuf>,
    /// The GT2 install.
    ovol: Arc<Ovol>,
    kinds: PartKinds,
    rows: CarRows,
    fill: [[u8; 6]; 8],
    /// What the presenter reads of GT2 once, at the first car of another title.
    base: std::cell::OnceCell<Arc<vehicle::base::Gt2Base>>,
    /// The tags that say which cars were made for rallies (None: [`Shop::rally_tires`] is off).
    rally: Option<Themes>,
    /// A maker's stages are climbed one by one ([`Shop::maker_stages`]).
    climbs: bool,
    /// The engine's parts are the vendors' ([`Shop::engine_vendors`]).
    vendors: bool,
    /// So are the other parts ([`Shop::part_makers`]).
    makers: bool,
    /// A traction control comes on with its part ([`Shop::traction_on`]).
    traction_on: bool,
    /// GT Auto has a one-off now and then ([`Shop::one_offs`]).
    one_offs: bool,
    /// The kinds GT2 never sold are for sale ([`Shop::part_kinds`]).
    pub(super) new_kinds: bool,
    /// The rev limiter and the torque camshafts among them ([`Shop::rev_parts`]).
    pub(super) rev_parts: bool,
    /// Whether a car came with a turbo or a supercharger, worked out once.
    pub(super) blown: std::cell::RefCell<std::collections::HashMap<String, bool>>,
    /// The last car asked for (reading a record means decoding all of it).
    last: std::cell::RefCell<Option<Arc<Car>>>,
    /// The figures worked out for a car on a set-up ([`Shop::figures`]).
    figures: std::cell::RefCell<std::collections::HashMap<FiguresKey, Option<Arc<OwnFigures>>>>,
}

/// An owned car's figures with its parts on (None: the figure is not known).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnFigures {
    pub power_w: Option<f64>,
    pub mass_kg: Option<f64>,
    pub curve: Option<menu::arcade::PowerCurve>,
}

/// What a car's figures depend on: the car, its set-up block and its graded parts' modifiers.
type FiguresKey = (String, Option<[u8; setup::SETUP_SIZE]>, String);

/// A car with its parts on, as the shop works on it.
pub struct Work {
    pub tune: Tune,
    /// Another title's car: its rows with the parts in them.
    own: Option<Box<vehicle::Presented>>,
    /// The graded parts' modifiers on it.
    pub(super) graded: Totals,
    /// The car's graded parts that are on it, without the one just fitted ([`Garage::put_on`]).
    pub(super) others: Vec<u32>,
    /// Only a part with no row of GT2's went on or came off: the car's set-up block stays as it is, also a missing one.
    pub(super) same_setup: bool,
}

impl Work {
    /// A stored set-up to read its fitted stages from, with no rows of its own (a preset's).
    pub(super) fn held(tune: Tune, gt2: bool) -> Held {
        Held { tune, gt2 }
    }

    /// The car's rows, to read its settings on.
    pub fn rows<'a>(&'a self, shop: &'a Shop, c: &OwnedCar) -> Result<Rows<'a>, Refusal> {
        let on = match &self.own {
            Some(p) => Rows::own(&p.rows, &shop.fill),
            None => Rows::gt2(shop.fitter(c)?),
        };
        Ok(on.with_ranges(super::parts::ranges(&self.graded)))
    }

    /// The race spec, before race start (so without the weight a title adds there, its driver).
    pub fn spec(&self, shop: &Shop, c: &OwnedCar) -> Result<RaceSpec, Refusal> {
        let mut s = self.rows(shop, c)?.spec(&self.tune)?;
        super::parts::fit(&mut s, &self.graded);
        Ok(s)
    }

    /// How much of the car's caps its graded parts ask for ([`super::parts::cap_used`]).
    pub fn cap_used(&self, shop: &Shop, c: &OwnedCar) -> Result<f64, Refusal> {
        if self.graded.is_empty() {
            return Ok(0.0);
        }
        Ok(super::parts::cap_used(&self.rows(shop, c)?.spec(&self.tune)?, &self.graded))
    }

    /// The stage of `kind` fitted (0: stock; a racing modification: its body).
    pub fn fitted(&self, shop: &Shop, c: &OwnedCar, kind: &ShopKind) -> Result<u8, Refusal> {
        Ok(match &self.own {
            Some(_) => own::stage(&self.tune, kind),
            None => shop.fitter(c)?.fitted(kind, &self.tune).unwrap_or(0),
        })
    }
}

/// A stored set-up whose parts are asked for, not built ([`Work::held`]).
pub(super) struct Held {
    tune: Tune,
    gt2: bool,
}

impl Held {
    /// The stage of `kind` it has (0: stock).
    pub(super) fn fitted(&self, shop: &Shop, c: &OwnedCar, kind: &ShopKind) -> Result<u8, Refusal> {
        Ok(if self.gt2 {
            shop.fitter(c)?.fitted(kind, &self.tune).unwrap_or(0)
        } else {
            own::stage(&self.tune, kind)
        })
    }
}

/// The kinds that act on another title's car through a GT2 row (`cardb::own`), not only through their option.
fn row_kind(item: Item) -> bool {
    matches!(
        item.kind().slot,
        PartKind::Asc | PartKind::Tcs | PartKind::BrakeController | PartKind::Lsd | PartKind::PropellerShaft
    ) || item.kind().slot == PartKind::Suspension
        || (item.kind().slot == PartKind::Gear && item.stage() == 3)
}

impl Shop {
    /// The shop of the first root with GT2's classic data.
    pub fn open(roots: &[PathBuf]) -> Result<Shop, String> {
        let mut why = Vec::new();
        for r in roots {
            match Shop::of(r, roots) {
                Ok(s) => return Ok(s),
                Err(e) => why.push(format!("{}: {e}", r.display())),
            }
        }
        Err(format!("the parts shop needs a GT2 install: {}", why.join("; ")))
    }

    fn of(root: &std::path::Path, roots: &[PathBuf]) -> Result<Shop, String> {
        let ovol = Ovol::shared(root).map_err(|e| e.to_string())?;
        let data = profile_classic::load::ClassicData::read(&ovol).map_err(|e| e.0)?;
        let kinds = ovol
            .read_record::<PartKinds>(&Key {
                id: PART_KINDS_ID.to_string(),
                kind: Kind::PartKinds.tag(),
                sub: 0,
            })
            .ok_or("no part kinds (an install from before GT2 item version 12)")?
            .map_err(|e| e.to_string())?;
        Ok(Shop {
            roots: roots.to_vec(),
            ovol,
            kinds,
            rows: data.cars,
            fill: data.gear_fill,
            base: Default::default(),
            rally: None,
            climbs: false,
            vendors: false,
            makers: false,
            traction_on: false,
            one_offs: false,
            new_kinds: false,
            rev_parts: false,
            blown: Default::default(),
            last: Default::default(),
            figures: Default::default(),
        })
    }

    /// With `on` the other titles' rally cars are sold dirt tires. GT2 gives a race car every tire it can fit; these
    /// titles' records sell a race car none for dirt, its rally cars among them, though they have the option.
    pub fn rally_tires(mut self, on: bool) -> Shop {
        self.rally = on.then(Themes::shipped);
        self
    }

    /// With `on` a maker's turbos and NA tunes are climbed stage by stage ([`super::ladder`]).
    pub fn maker_stages(mut self, on: bool) -> Shop {
        self.climbs = on;
        self
    }

    /// With `on` the engine's parts come from the vendors of the second generation ([`career::parts::vendor`]), and GT2's
    /// own turbos and NA tunes are not sold: the originals and those a car has stay.
    pub fn engine_vendors(mut self, on: bool) -> Shop {
        self.vendors = on;
        self
    }

    /// With `on` (and the vendors) every other part has makers in the four tiers too ([`career::parts::makers`]): GT2's own
    /// are not sold, those a car has stay, and nothing but the racing modification is for good.
    pub fn part_makers(mut self, on: bool) -> Shop {
        self.makers = on;
        self
    }

    /// With `on` a traction control works as soon as its part is fitted ([`Shop::start_traction`]).
    pub fn traction_on(mut self, on: bool) -> Shop {
        self.traction_on = on;
        self
    }

    /// GT2's traction control parts come switched off: their setting starts at 1, the lowest, and the level that stands
    /// for is the row's `min`, 0, which the physics reads as no traction control. A player who fits one and never opens
    /// Settings has bought nothing. It starts in the middle of its range instead.
    pub(super) fn start_traction(&self, on: &Rows<'_>, t: &mut Tune) -> Result<(), Refusal> {
        if let Some(r) = on.read(t, Setting::Tcs)?.first().filter(|r| self.traction_on && r.value <= r.min)
            && on.fitted(t)?.tcs.min == 0
        {
            on.write(t, Setting::Tcs, r.at, (r.min + r.max + 1) / 2)?;
        }
        Ok(())
    }

    pub(super) fn makers(&self) -> bool {
        self.makers && self.vendors
    }

    /// Whose parts there are.
    pub fn today(&self) -> Today {
        Today { vendors: self.vendors, makers: self.makers() }
    }

    /// A part of `kind` stays on the car it was fitted to.
    pub fn for_good(&self, kind: &ShopKind) -> bool {
        kind.permanent && (!self.makers() || kind.slot == PartKind::RacingModify)
    }

    /// What car `c` has to have before it takes `item`: GT2's own part, which is for good there. With the makers a weight
    /// reduction is whole by itself, and the racing modification asks for one of the last stage on the car, whoever made it.
    pub fn missing(&self, c: &OwnedCar, item: Item) -> Option<Item> {
        let has = |n: &Item| match self.makers() {
            true => item.kind() == n.kind() || matches!(self.fitted(c, n.kind()), Ok(Some(s)) if s >= n.stage()),
            false => c.owns_standard(*n),
        };
        item.needs().filter(|n| !has(n))
    }

    /// With `on` GT Auto has a one-off part now and then ([`career::parts::oneoff`]).
    pub fn one_offs(mut self, on: bool) -> Shop {
        self.one_offs = on;
        self
    }

    pub(super) fn has_one_offs(&self) -> bool {
        self.one_offs
    }

    pub(super) fn vendors(&self) -> bool {
        self.vendors
    }

    /// Whether GT2's own part `item` is for sale on the cars that are offered it.
    pub fn sells_standard(&self, item: Item) -> bool {
        let made = || makers::always_made(item.kind().id, item.stage());
        !(self.vendors && LADDER.contains(&item.kind().id) || self.makers() && made())
    }

    pub(super) fn climbs(&self) -> bool {
        self.climbs
    }

    /// Whether car `id` is sold an option its record locks: a rally car's dirt tires ([`Shop::rally_tires`]).
    fn opened(&self, id: &str, p: &PartOption) -> bool {
        let rally = || self.rally.as_ref().is_some_and(|t| t.of_car(id).iter().any(|t| t == RALLY));
        p.offered == Offered::Locked && p.kind == "tires" && p.stage == DIRT && rally()
    }

    /// GT2's part tables.
    pub fn rows(&self) -> &CarRows {
        &self.rows
    }

    /// Car `id`'s record, from the first root that has it.
    pub fn record(&self, id: &str) -> Result<Arc<Car>, Refusal> {
        if let Some(c) = self.last.borrow().as_ref().filter(|c| c.id == id) {
            return Ok(c.clone());
        }
        let none = || Refusal::Data(format!("{id}: no car record installed"));
        let (_, o) = crate::race::root_with(&self.roots, id, Kind::Car).ok_or_else(none)?;
        let car = o
            .read_record::<Car>(&Key {
                id: id.to_string(),
                kind: Kind::Car.tag(),
                sub: 0,
            })
            .ok_or_else(none)?
            .map_err(|e| Refusal::Data(format!("{id}: {e}")))?;
        let car = Arc::new(car);
        *self.last.borrow_mut() = Some(car.clone());
        Ok(car)
    }

    /// The items car `id` is offered, in item order: its record's `Sold` options, and a rally car's dirt tires. On
    /// another title's car an item that would change nothing is left out.
    pub fn offers(&self, id: &str) -> Result<Vec<Offer>, Refusal> {
        let car = self.record(id)?;
        let tuning = car
            .tuning
            .as_ref()
            .ok_or_else(|| Refusal::Data(format!("{id}: no part options in its record")))?;
        let gt2 = id.starts_with("gt2-");
        let mut v: Vec<Offer> = tuning
            .parts
            .iter()
            .filter(|p| p.offered == Offered::Sold || (!gt2 && self.opened(id, p)))
            .filter_map(|p| {
                let item = Item::of(&p.kind, p.stage)?;
                let price = p.price.or((p.offered == Offered::Locked).then_some(RALLY_TIRES_PRICE))?;
                (gt2 || !p.effect.is_empty() || row_kind(item)).then_some(Offer { item, price })
            })
            .collect();
        v.sort_by_key(|o| o.item);
        Ok(v)
    }

    /// The parts car `c` is offered that a graded one could go on as now (kind, stage): what its prize parts are drawn
    /// from.
    pub fn can_win(&self, c: &OwnedCar) -> Result<Vec<(&'static str, u8)>, Refusal> {
        let open = |i: &Item| self.missing(c, *i).is_none();
        Ok(self.offers(&c.id)?.iter().map(|o| o.item).filter(open).map(|i| (i.kind().id, i.stage())).collect())
    }

    /// An item's name for a message: the kind's English name and the stage when it has more than one.
    pub fn name(&self, item: Item) -> String {
        let name = self.kind_name(item.kind());
        match item.kind().stages {
            1 => name,
            _ => format!("{name} stage {}", item.stage()),
        }
    }

    pub fn kind_name(&self, kind: &ShopKind) -> String {
        self.kinds
            .kinds
            .iter()
            .find(|k| k.id == kind.id)
            .and_then(|k| k.names.iter().find(|(l, _)| l.starts_with("en")).or(k.names.first()))
            .map_or_else(|| kind.id.to_string(), |(_, n)| n.clone())
    }

    fn fitter(&self, c: &OwnedCar) -> Result<Fitter<'_>, Refusal> {
        let code = c
            .gt2_code()
            .ok_or_else(|| Refusal::Data(format!("{}: not in GT2's tables", c.id)))?;
        Ok(Fitter::new(&self.rows, &self.fill, code)?)
    }

    /// Another title's car presented with the parts of `stored`.
    fn present(
        &self,
        c: &OwnedCar,
        stored: &Tune,
        new: Option<PartKind>,
        graded: Totals,
    ) -> Result<Work, Refusal> {
        let rec = self.record(&c.id)?;
        let base = match self.base.get() {
            Some(b) => b.clone(),
            None => {
                let b = Arc::new(vehicle::base::Gt2Base::read(&self.ovol).map_err(Refusal::Data)?);
                self.base.get_or_init(|| b).clone()
            }
        };
        let pr = vehicle::Presenter::on(base, &self.ovol);
        let (p, tune) = own::present(&pr, &rec, &self.rows, &self.fill, stored, new, super::parts::ranges(&graded))
            .map_err(Refusal::Data)?;
        Ok(Work {
            tune,
            own: Some(Box::new(p)),
            graded,
            others: c.graded_on.clone(),
            same_setup: false,
        })
    }

    /// The car with its parts on: its own set-up, else the one a car that enters the garage has.
    pub fn work(&self, c: &OwnedCar) -> Result<Work, Refusal> {
        self.work_on(c, c.setup.as_ref().map(setup::decode))
    }

    /// Car `c`'s power, weight and power curve with its parts on, as GT Auto shows them (GT2's `80075840` and the
    /// spec's weight); None: they cannot be worked out (logged once).
    pub fn figures(&self, c: &OwnedCar) -> Option<Arc<OwnFigures>> {
        let key = (c.id.clone(), c.setup, c.totals().to_string());
        if let Some(f) = self.figures.borrow().get(&key) {
            return f.clone();
        }
        let f = match self.work(c).and_then(|w| w.spec(self, c)) {
            Ok(spec) => {
                let sp = cardb::engine::shown_power(&spec);
                Some(Arc::new(OwnFigures {
                    power_w: Some(sp.power_kw() * 1000.0).filter(|w| *w > 0.0),
                    mass_kg: Some(f64::from(spec.body.weight.0)).filter(|m| *m > 0.0),
                    curve: super::gtauto::curve_of(&sp),
                }))
            }
            Err(e) => {
                crate::race::log(&format!("garage: {}: its rated figures are shown: {e}", c.id));
                None
            }
        };
        self.figures.borrow_mut().insert(key, f.clone());
        f
    }

    /// The car on the stored set-up `stored` (None: as it enters the garage).
    pub fn work_on(&self, c: &OwnedCar, stored: Option<Tune>) -> Result<Work, Refusal> {
        if c.gt2_code().is_none() {
            return self.present(c, &stored.unwrap_or_default(), None, c.totals());
        }
        let tune = match stored {
            Some(t) => t,
            None => self.fitter(c)?.garage_setup()?,
        };
        Ok(Work {
            tune,
            own: None,
            graded: c.totals(),
            others: c.graded_on.clone(),
            same_setup: false,
        })
    }

    /// Car `c`'s set-up block: its own, else the one GT2 gives a car that enters the garage.
    pub fn setup(&self, c: &OwnedCar) -> Result<[u8; setup::SETUP_SIZE], Refusal> {
        Ok(setup::encode(&self.work(c)?.tune))
    }

    /// The stage fitted on car `c` of `kind` (0: stock).
    pub fn fitted(&self, c: &OwnedCar, kind: &ShopKind) -> Result<Option<u8>, Refusal> {
        self.work(c)?.fitted(self, c, kind).map(Some)
    }

    /// Car `c` with stage `stage` of `kind` on (0: the stock part; a racing modification on a GT2 car: its body),
    /// and the body it then runs. The part is the Standard one ([`Shop::with_part`]: a graded one).
    pub fn with(&self, c: &OwnedCar, kind: &ShopKind, stage: u8) -> Result<(Work, Option<String>), Refusal> {
        self.with_make(c, kind, stage, None)
    }

    fn with_make(
        &self,
        c: &OwnedCar,
        kind: &ShopKind,
        stage: u8,
        make: Option<&Make>,
    ) -> Result<(Work, Option<String>), Refusal> {
        let new = make.map(|m| (kind.id, m));
        let others: Vec<&Part> =
            c.parts.iter().filter(|p| p.kind != kind.id && c.graded_on.contains(&p.id)).collect();
        let ids: Vec<u32> = others.iter().map(|p| p.id).collect();
        let (mut w, body) = self.refit(c, kind, stage, c.totals_of(&ids, new))?;
        // the fit may have taken another kind off (an NA tune the turbo): its graded part no longer counts
        w.others = Vec::new();
        for p in others {
            if career::parts::kinds::is(&p.kind) {
                if self.kind_stays(c, &w, &p.kind)? {
                    w.others.push(p.id);
                }
                continue;
            }
            let Some(k) = items::kind_of(&p.kind) else { continue };
            let on = w.fitted(self, c, k)?;
            // (a kit's piece or an exclusive may be on as a lower stage)
            if on == p.stage || (on > 0 && p.any_stage()) {
                w.others.push(p.id);
            }
        }
        w.graded = c.totals_of(&w.others, new);
        // the brakes open the brake controller's setting, and changing them leaves it as it was
        if kind.slot == PartKind::Brake {
            let (mut t, on) = (w.tune, w.rows(self, c)?);
            for r in on.read(&t, Setting::BrakeBalance)?.into_iter().filter(|r| r.value > r.max) {
                on.write(&mut t, Setting::BrakeBalance, r.at, r.max)?;
            }
            w.tune = t;
        }
        if kind.slot == PartKind::Tcs {
            let (mut t, on) = (w.tune, w.rows(self, c)?);
            self.start_traction(&on, &mut t)?;
            w.tune = t;
        }
        Ok((w, body))
    }

    fn refit(
        &self,
        c: &OwnedCar,
        kind: &ShopKind,
        stage: u8,
        graded: Totals,
    ) -> Result<(Work, Option<String>), Refusal> {
        let mut w = self.work(c)?;
        w.graded = graded;
        if c.gt2_code().is_none() {
            own::put_stage(&mut w.tune, kind, stage);
            return Ok((self.present(c, &w.tune, Some(kind.slot), w.graded)?, c.body.clone()));
        }
        let f = self.fitter(c)?;
        if kind.slot != PartKind::RacingModify {
            f.fit(&mut w.tune, kind, stage)?;
            return Ok((w, c.body.clone()));
        }
        if !RACING_BODIES.contains(&stage) {
            return Err(Refusal::NoBody(stage));
        }
        f.fit(&mut w.tune, kind, stage).map_err(|e| match e {
            FitError::NoSuchStage { .. } => Refusal::NoBody(stage),
            e => e.into(),
        })?;
        let id = f.racing_body(&w.tune).and_then(crate::race_draw::car_id);
        Ok((w, id.filter(|b| *b != c.id)))
    }

    /// Car `c` with the part `p` on, whatever its grade.
    pub fn with_part(&self, c: &OwnedCar, p: &Part) -> Result<(Work, Option<String>), Refusal> {
        if career::parts::kinds::is(&p.kind) {
            return Ok((self.with_kind(c, p)?, c.body.clone()));
        }
        let item = p.base().ok_or_else(|| Refusal::Data(format!("no part {} stage {}", p.kind, p.stage)))?;
        let mut stage = item.stage();
        if p.any_stage() {
            stage = self.offer_for(c, p)?.ok_or_else(|| Refusal::NotOffered(self.name(item)))?.item.stage();
            // (it never makes less of a part that stays on)
            if self.for_good(item.kind()) {
                stage = stage.max(c.best_standard(&p.kind));
            }
        }
        self.with_make(c, item.kind(), stage, p.make.as_ref())
    }

    /// What car `c` is offered that the part `p` goes on as: its own kind and stage, and for a kit's piece
    /// or an exclusive (4.5) the nearest stage below when the car is not offered that one. An exclusive goes only
    /// on cars of its line. None: it does not fit the car.
    pub fn offer_for(&self, c: &OwnedCar, p: &Part) -> Result<Option<Offer>, Refusal> {
        if p.made_for().is_some_and(|l| !l.cars.contains(&c.id.as_str())) {
            return Ok(None);
        }
        let lower = p.any_stage() && !(p.kind == "tires" && p.stage == DIRT);
        let stage = |n: u8| n == p.stage || (lower && n < p.stage);
        let fits = |o: &&Offer| o.item.kind().id == p.kind && stage(o.item.stage());
        Ok(self.offers(&c.id)?.iter().filter(fits).max_by_key(|o| o.item.stage()).copied())
    }

    /// [`Shop::with`] for a shop item (`body`: the racing modification's, 1 to 4).
    pub fn with_item(&self, c: &OwnedCar, item: Item, body: u8) -> Result<(Work, Option<String>), Refusal> {
        let stage = if item == Item::RACING_MODIFICATION && c.gt2_code().is_some() {
            body
        } else {
            item.stage()
        };
        self.with(c, item.kind(), stage)
    }

    /// The set-up car `c` drives a race on: GT2's event tires (`80018004`), for this drive only. A rally goes on
    /// the dirt tires when the car owns them (the last ones it got), and dirt tires do not go on any other race: the
    /// stock ones do. The car as it drives is given back.
    pub fn for_race(&self, c: &OwnedCar, rally: bool) -> Result<OwnedCar, Refusal> {
        let mut c = c.clone();
        let (Some(kind), Some(dirt)) = (items::kind_of("tires"), Item::of("tires", DIRT)) else {
            return Ok(c);
        };
        let on = self.work(&c)?.fitted(self, &c, kind)? == DIRT;
        let stage = match (rally, on) {
            (true, false) if c.owns(dirt) => DIRT,
            (false, true) => 0,
            _ => return Ok(c),
        };
        let w = self.with(&c, kind, stage)?.0;
        let last = c.parts.iter().rev().find(|p| p.kind == kind.id && p.stage == stage);
        let graded = last.filter(|p| p.make.is_some()).map(|p| p.id);
        c.put_on(&w, graded);
        Ok(c)
    }
}

/// What a graded part costs where its shop item costs `item` credits.
pub fn graded_price(item: u32, make: &Make) -> i64 {
    career::parts::price(i64::from(item), make)
}

/// The dirt tires' stage.
pub const DIRT: u8 = cardb::shop::DIRT_TIRES;

/// What a rally car's dirt tires cost where its record has no price: what GT3's rally cars pay.
const RALLY_TIRES_PRICE: u32 = 13_000;

impl OwnedCar {
    /// The car as `w` has it: its set-up, and which graded parts are on (`new`: the one just fitted).
    pub(super) fn put_on(&mut self, w: &Work, new: Option<u32>) {
        if !w.same_setup {
            self.setup = Some(setup::encode(&w.tune));
        }
        // (a part just fitted has its settings as it came)
        self.dials.retain(|id, _| w.others.contains(id));
        self.graded_on.clone_from(&w.others);
        self.graded_on.extend(new);
        self.graded_on.sort_unstable();
    }
}

impl Garage {
    fn shop_car(&self, car: usize) -> Result<&OwnedCar, Refusal> {
        self.cars.get(car).ok_or(Refusal::NoCar)
    }

    /// Buys `item` for car `car`. GT2's checks in GT2's order: not offered, credits, owned, the part needed first.
    /// The credits go, the car's value (when known) grows by the price, and the part is the car's; it is fitted too
    /// unless `how` says only. Returns the price.
    pub fn buy_part(&mut self, shop: &Shop, car: usize, item: Item, how: Buy, body: u8) -> Result<i64, Refusal> {
        let c = self.shop_car(car)?;
        let price = shop
            .offers(&c.id)?
            .iter()
            .find(|o| o.item == item && shop.sells_standard(item))
            .map(|o| i64::from(o.price))
            .ok_or_else(|| Refusal::NotOffered(shop.name(item)))?;
        let held = self.progress.credits;
        if held < price {
            return Err(Refusal::Credits { price, held });
        }
        if c.owns_standard(item) {
            return Err(Refusal::Owned(shop.name(item)));
        }
        // (without the makers a graded one is not enough, with them the racing modification takes any that is on)
        if let Some(n) = shop.missing(c, item) {
            return Err(Refusal::Needs(shop.name(n)));
        }
        // the fit is worked out before anything is paid, so a failed one costs nothing
        let fit = match how {
            // (one that stays on goes on at once, or under the graded one that is on)
            Buy::Only if !shop.for_good(item.kind()) || c.graded_of(item.kind().id).is_some() => None,
            _ => Some(shop.with_item(c, item, body)?),
        };
        self.progress.spend(price).map_err(Refusal::Data)?;
        let id = self.next_part().map_err(Refusal::Data)?;
        let c = &mut self.cars[car];
        c.parts.push(Part::standard(id, item, Origin::Shop, Some(price)));
        c.value = c.value.map(|v| v.saturating_add(price));
        if let Some((w, body)) = fit {
            c.put_on(&w, None);
            c.body = body;
        }
        Ok(price)
    }

    /// Gives car `car` GT2's own part `item` for nothing, fitted when `fit` says so (one that stays on always is).
    /// Returns its id.
    pub fn give_standard(&mut self, shop: &Shop, car: usize, item: Item, fit: bool) -> Result<u32, Refusal> {
        let c = self.shop_car(car)?;
        if !shop.offers(&c.id)?.iter().any(|o| o.item == item) {
            return Err(Refusal::NotOffered(shop.name(item)));
        }
        if c.owns_standard(item) {
            return Err(Refusal::Owned(shop.name(item)));
        }
        let w = (fit || shop.for_good(item.kind())).then(|| shop.with_item(c, item, 1)).transpose()?;
        let id = self.next_part().map_err(Refusal::Data)?;
        let c = &mut self.cars[car];
        c.parts.push(Part::standard(id, item, Origin::Shop, None));
        if let Some((w, body)) = w {
            c.put_on(&w, None);
            c.body = body;
        }
        Ok(id)
    }

    /// Gives car `car` a graded part (won, or bought: `paid`), by its serial number, fitted when `fit` says so. A graded
    /// part always comes off again, of any kind: a Standard one that stays on is then back on. Returns its id.
    pub fn give_graded(
        &mut self,
        shop: &Shop,
        car: usize,
        serial: &str,
        (origin, paid): (Origin, Option<i64>),
        fit: bool,
    ) -> Result<u32, Refusal> {
        let (kind, stage, make) = career::parts::decode(serial).map_err(Refusal::Data)?;
        if !career::parts::kinds::is(kind) && Item::of(kind, stage).is_none() {
            return Err(Refusal::Data(format!("no part {kind} stage {stage}")));
        }
        let c = self.shop_car(car)?;
        let mut p = Part { id: 0, kind: kind.into(), stage, make: Some(make), origin, paid };
        if let Some(why) = self.cannot_take(shop, c, &p)? {
            return Err(why);
        }
        if fit {
            self.climb_first(shop, car, &p)?;
        }
        let with = fit.then(|| shop.with_part(c, &p)).transpose()?;
        let id = self.next_part().map_err(Refusal::Data)?;
        p.id = id;
        let c = &mut self.cars[car];
        c.parts.push(p.clone());
        c.value = c.value.map(|v| v.saturating_add(paid.unwrap_or(0)));
        if let Some((w, _)) = with {
            c.put_on(&w, Some(id));
            self.climbed(shop, car, &p)?;
        }
        Ok(id)
    }

    /// Buys the graded part `serial` of this period's stock for car `car`: the checks of [`Garage::buy_part`], then
    /// [`Garage::give_graded`]. Returns the price.
    pub fn buy_graded(&mut self, shop: &Shop, car: usize, serial: &str, how: Buy) -> Result<i64, Refusal> {
        let gone = || Refusal::Data(format!("{serial} is not in stock"));
        let (kind, stage, make) = career::parts::decode(serial).map_err(Refusal::Data)?;
        let s = self.stock_for(shop, car)?.into_iter().find(|s| s.kind == kind && s.stage == stage && s.make == make);
        let s = s.ok_or_else(gone)?;
        let c = self.shop_car(car)?;
        let p = Part { make: Some(make), ..Part::blank(s.kind, s.stage) };
        let under = shop.price_under(c, &p)?.ok_or_else(|| Refusal::NotOffered(shop.part_name(s.kind, s.stage)))?;
        self.climb_first(shop, car, &p)?;
        let price = career::parts::price(under, &s.make);
        let held = self.progress.credits;
        if held < price {
            return Err(Refusal::Credits { price, held });
        }
        self.give_graded(shop, car, serial, (Origin::Shop, Some(price)), how == Buy::Fit)?;
        self.progress.spend(price).map_err(Refusal::Data)?;
        if s.make.one_off.is_some() {
            self.one_off_bought = Some(career::parts::stock::period(self.progress.day));
        }
        Ok(price)
    }

    /// True when the part `p` of car `car` is on it. A Standard part that stays on always is (maybe under a graded one).
    fn is_on(&self, shop: &Shop, car: usize, p: &Part) -> Result<bool, Refusal> {
        let c = self.shop_car(car)?;
        if p.make.is_some() {
            return Ok(c.graded_on.contains(&p.id));
        }
        let Some(item) = p.base() else { return Ok(false) };
        let (good, graded) = (shop.for_good(item.kind()), c.graded_of(&p.kind).is_some());
        if graded {
            return Ok(good);
        }
        // (one that came off while the makers were on is not on the car)
        let on = shop.fitted(c, item.kind())?;
        Ok(if good { on >= Some(p.stage) } else { on == Some(p.stage) })
    }

    /// Why the graded part `p` cannot go to car `c` (GT Auto sells that car the same part and stage; a
    /// kit's piece: [`Shop::offer_for`]).
    pub fn cannot_take(&self, shop: &Shop, c: &OwnedCar, p: &Part) -> Result<Option<Refusal>, Refusal> {
        if career::parts::kinds::is(&p.kind) {
            return shop.kind_barred(c, &p.kind);
        }
        let Some(item) = p.base() else { return Ok(Some(Refusal::NotOffered(p.kind.clone()))) };
        let Some(offer) = shop.offer_for(c, p)? else {
            return Ok(Some(match p.made_for().filter(|l| !l.cars.contains(&c.id.as_str())) {
                Some(l) => Refusal::OtherLine(l.name.into()),
                None => Refusal::NotOffered(shop.name(item)),
            }));
        };
        let needs = shop.missing(c, offer.item).filter(|_| p.grade() != Grade::Kit);
        Ok(needs.map(|n| Refusal::Needs(shop.name(n))))
    }

    /// Moves the graded part `id`, on no car, to car `car`. A Standard part stays with its car, as in GT2.
    pub fn move_part(&mut self, shop: &Shop, car: usize, id: u32) -> Result<(), Refusal> {
        let (at, p) = self.part(id).ok_or_else(|| Refusal::Data(format!("no part {id}")))?;
        let name = shop.part_name(&p.kind, p.stage);
        if at == At::Car(car) {
            return Ok(());
        }
        if p.make.is_none() {
            return Err(Refusal::Data(format!("{name} stays with its car")));
        }
        if let At::Car(k) = at
            && self.is_on(shop, k, p)?
        {
            return Err(Refusal::Data(format!("{name} is on another car")));
        }
        if let Some(why) = self.cannot_take(shop, self.shop_car(car)?, p)? {
            return Err(why);
        }
        self.not_held(shop, at, p)?;
        self.bring(car, id);
        Ok(())
    }

    /// The part `id` is car `car`'s from now on.
    pub(super) fn bring(&mut self, car: usize, id: u32) {
        if self.cars[car].parts.iter().any(|p| p.id == id) {
            return;
        }
        if let Some(p) = self.remove_part(id) {
            let c = &mut self.cars[car];
            c.value = c.value.map(|v| v.saturating_add(p.paid.unwrap_or(0)));
            c.parts.push(p);
        }
    }

    /// What the part `id` brings when sold from car `car`'s page (PD5: a quarter of what it costs on its car; one on no
    /// car, on this page's car or the first in the garage that it fits), or why it cannot be sold.
    pub fn part_quote(&self, shop: &Shop, car: usize, id: u32) -> Result<i64, Refusal> {
        let (at, p) = self.part(id).ok_or_else(|| Refusal::Data(format!("no part {id}")))?;
        let k = if let At::Car(k) = at { k } else { car };
        if at != At::Loose && self.is_on(shop, k, p)? {
            return Err(Refusal::Data(format!("{} is on the car", shop.part_name(&p.kind, p.stage))));
        }
        self.not_held(shop, at, p)?;
        let mut offer = shop.price_under(self.shop_car(k)?, p)?;
        if at == At::Loose {
            for c in &self.cars {
                offer = match offer {
                    None => shop.price_under(c, p)?,
                    some => some,
                };
            }
            if offer.is_none() {
                return Err(Refusal::Data(format!("no car here takes {}", shop.part_name(&p.kind, p.stage))));
            }
        }
        let price = offer.unwrap_or(0);
        Ok(p.worth(price) / super::sell::SHARE as i64)
    }

    /// Sells the part `id`. Returns what it brought.
    pub fn sell_part(&mut self, shop: &Shop, car: usize, id: u32) -> Result<i64, Refusal> {
        let get = self.part_quote(shop, car, id)?;
        self.progress.earn(get).map_err(Refusal::Data)?;
        self.remove_part(id);
        Ok(get)
    }

    /// Fits the graded part `id` of car `car`.
    pub fn fit_graded(&mut self, shop: &Shop, car: usize, id: u32) -> Result<(), Refusal> {
        let c = self.shop_car(car)?;
        let no = || Refusal::Data(format!("no graded part {id} on this car"));
        let p = c.parts.iter().find(|p| p.id == id && p.make.is_some()).ok_or_else(no)?.clone();
        if let Some(why) = career::parts::kinds::is(&p.kind).then(|| shop.kind_barred(c, &p.kind)).transpose()?.flatten() {
            return Err(why);
        }
        self.climb_first(shop, car, &p)?;
        let (w, _) = shop.with_part(c, &p)?;
        self.cars[car].put_on(&w, Some(id));
        self.climbed(shop, car, &p)
    }

    /// Fits an owned part on car `car` (its settings at GT2's defaults again). A part that cannot come off was
    /// fitted when it was bought: refused, unless a graded one is on over it, or it came off while the makers were on.
    pub fn fit_part(&mut self, shop: &Shop, car: usize, item: Item) -> Result<(), Refusal> {
        let c = self.shop_car(car)?;
        if !c.owns_standard(item) {
            return Err(Refusal::NotOwned(shop.name(item)));
        }
        let kind = item.kind();
        if shop.for_good(kind) && c.graded_of(kind.id).is_none() && shop.fitted(c, kind)? >= Some(item.stage()) {
            return Err(Refusal::ForGood(shop.name(item)));
        }
        let (w, _) = shop.with(c, item.kind(), item.stage())?;
        self.cars[car].put_on(&w, None);
        Ok(())
    }

    /// Puts the stock part of `kind` back on car `car`; the part that comes off stays owned. Where Standard parts stay
    /// on, the best of those is what comes back from under a graded one.
    pub fn fit_stock(&mut self, shop: &Shop, car: usize, kind: &ShopKind) -> Result<(), Refusal> {
        let c = self.shop_car(car)?;
        let graded = c.graded_of(kind.id).is_some();
        if shop.for_good(kind) && !graded {
            return Err(Refusal::ForGood(shop.kind_name(kind)));
        }
        if shop.fitted(c, kind)? == Some(0) && !graded {
            return Err(Refusal::Stock(shop.kind_name(kind)));
        }
        let back = if shop.for_good(kind) { c.best_standard(kind.id) } else { 0 };
        let (w, _) = shop.with(c, kind, back)?;
        self.cars[car].put_on(&w, None);
        Ok(())
    }

    /// The parts a car comes with (`8001781C`: a race car has every tire it can fit), given to car `car` when it is
    /// new. Returns how many.
    pub fn give_included(&mut self, shop: &Shop, car: usize) -> Result<usize, Refusal> {
        let c = self.shop_car(car)?;
        let all: Vec<Item> = match c.gt2_code() {
            Some(code) => items::included(&shop.rows, cardb::build::car_row(&shop.rows, code)?),
            None if shop.record(&c.id)?.description.kind == Some(CarKind::Race) => {
                let tires = |o: &Offer| o.item.kind().slot == PartKind::TiresFront;
                shop.offers(&c.id)?.iter().filter(|o| tires(o)).map(|o| o.item).collect()
            }
            None => Vec::new(),
        };
        let new: Vec<Item> = all.into_iter().filter(|i| !c.owns(*i)).collect();
        for i in &new {
            let id = self.next_part().map_err(Refusal::Data)?;
            self.cars[car].parts.push(Part::standard(id, *i, Origin::Car, Some(0)));
        }
        Ok(new.len())
    }

    /// One `garage part ...` step (after the word `part`) on the current car: what it did and whether the garage
    /// changed, or why it was refused (nothing changed).
    pub fn part_step(&mut self, shop: &Shop, step: &str) -> Result<(String, bool), String> {
        const USE: &str = "list | buy KIND STAGE [only] [body N] | fit KIND STAGE | stock KIND | give SERIAL [fit] | standard KIND STAGE [fit] | roll BRAND KIND STAGE [fit] | fit-id ID | dial KIND N STEP | kit KIT PIECE | wheel KEY (or stock)";
        let bad = || format!("{step:?}: {USE}");
        let w: Vec<&str> = step.split_whitespace().collect();
        let item = |kind: &str, stage: &str| -> Result<Item, String> {
            let n = stage.parse().map_err(|_| bad())?;
            Item::of(kind, n).ok_or_else(|| format!("no part {kind} stage {n}"))
        };
        let at = self.current.ok_or_else(|| Refusal::NoCar.to_string())?;
        let said = match w.as_slice() {
            ["list"] => return self.part_list(shop, at).map(|s| (s, false)).map_err(|e| e.to_string()),
            ["buy", kind, stage, rest @ ..] => {
                let item = item(kind, stage)?;
                let (how, rest) = match rest {
                    ["only", rest @ ..] => (Buy::Only, rest),
                    _ => (Buy::Fit, rest),
                };
                let body = match rest {
                    [] => 1,
                    ["body", n] if item == Item::RACING_MODIFICATION => n.parse().map_err(|_| bad())?,
                    _ => return Err(bad()),
                };
                let price = self.buy_part(shop, at, item, how, body).map_err(|e| e.to_string())?;
                let fitted = how == Buy::Fit || shop.for_good(item.kind());
                format!(
                    "{} bought for {price} Cr.{}",
                    shop.name(item),
                    if fitted { " and fitted" } else { "" }
                )
            }
            ["wheel", key] => {
                let id = match *key {
                    "stock" => 0,
                    _ => draw::wheels::code_of(key).ok_or_else(|| format!("no wheel {key}"))?,
                };
                let price = self.buy_wheel(shop, at, id).map_err(|e| e.to_string())?;
                format!("wheel {key} fitted for {price} Cr.")
            }
            ["fit", kind, stage] => {
                let item = item(kind, stage)?;
                self.fit_part(shop, at, item).map_err(|e| e.to_string())?;
                format!("{} fitted", shop.name(item))
            }
            // (steps for scripts: a part by its serial, a rolled one, a kit's piece)
            ["give", serial, rest @ ..] if matches!(rest, [] | ["fit"]) => {
                let id = self
                    .give_graded(shop, at, serial, (Origin::Prize, None), !rest.is_empty())
                    .map_err(|e| e.to_string())?;
                format!("part {id} {serial} given")
            }
            // (GT2's own part, sold or not: a car from before the engine's vendors)
            ["standard", kind, stage, rest @ ..] if matches!(rest, [] | ["fit"]) => {
                let item = item(kind, stage)?;
                let id = self.give_standard(shop, at, item, !rest.is_empty()).map_err(|e| e.to_string())?;
                format!("part {id} {} given", shop.name(item))
            }
            ["roll", brand, kind, stage, rest @ ..] if matches!(rest, [] | ["fit"]) => {
                let (kind, stage) = match career::parts::kinds::find(kind) {
                    Some(k) => (k.id, stage.parse().map_err(|_| bad())?),
                    None => item(kind, stage).map(|i| (i.kind().id, i.stage()))?,
                };
                let n = self.parts_made + 1;
                let draw = |w: &str| self.events.draw64(&format!("part {n} {w}"));
                let (name, make) = match career::parts::exclusive::line_of_brand(brand) {
                    // (an exclusive: the brand is X and its line's key)
                    Some(l) => (l.name, l.part(kind).map(|p| l.roll(p, &draw))),
                    None => {
                        let b = career::parts::brand(brand).ok_or_else(|| format!("no brand {brand}"))?;
                        (b.name, roll_now(b, kind, stage, shop.today(), &draw))
                    }
                };
                let serial = make
                    .and_then(|m| career::parts::serial(kind, stage, &m))
                    .ok_or_else(|| format!("{name} makes no {kind}"))?;
                let id = self
                    .give_graded(shop, at, &serial, (Origin::Prize, None), !rest.is_empty())
                    .map_err(|e| e.to_string())?;
                format!("part {id} {serial} rolled")
            }
            ["kit", kit, piece] => {
                let id = career::parts::PieceId { kit: kit.parse().map_err(|_| bad())?, piece: piece.parse().map_err(|_| bad())? };
                let (p, make) = id.piece().zip(id.make()).ok_or_else(|| format!("no kit {kit} piece {piece}"))?;
                let won = career::parts::prize::Won { kind: p.kind, stage: p.stage, make, keep: None };
                let id = self.win_part(&won)?;
                format!("part {id} of a kit won")
            }
            ["fit-id", id] => {
                let id = id.parse().map_err(|_| bad())?;
                self.fit_graded(shop, at, id).map_err(|e| e.to_string())?;
                format!("part {id} fitted")
            }
            ["stock", kind] if career::parts::kinds::is(kind) => {
                self.take_off(shop, at, kind).map_err(|e| e.to_string())?;
                format!("{kind} taken off")
            }
            // (a setting of a part of the new kinds: which of the kind's own, and the step)
            ["dial", kind, n, step] => {
                let (n, step) = (n.parse::<usize>().map_err(|_| bad())?, step.parse::<i8>().map_err(|_| bad())?);
                let d = career::parts::kinds::dials_of(kind).find(|d| d.at == n).ok_or_else(|| format!("no setting {n} of {kind}"))?;
                let set = self.cars[at].set_dial(d, step);
                format!("{kind} setting {n} at {step}{}", if set { "" } else { " (no change)" })
            }
            ["stock", kind] => {
                let kind = items::kind_of(kind).ok_or_else(|| format!("no part kind {kind}"))?;
                self.fit_stock(shop, at, kind).map_err(|e| e.to_string())?;
                format!("stock {} fitted", shop.kind_name(kind))
            }
            _ => return Err(bad()),
        };
        Ok((format!("{} ({})", said, self.cars[at].id), true))
    }

    /// The offers of car `car` as text: one line each, the owned and fitted ones marked.
    fn part_list(&self, shop: &Shop, car: usize) -> Result<String, Refusal> {
        let c = self.shop_car(car)?;
        let mut s = format!("parts for {}", c.id);
        for o in shop.offers(&c.id)? {
            let k = o.item.kind();
            let on = match shop.fitted(c, k)? {
                Some(n) if *k == *Item::RACING_MODIFICATION.kind() => n > 0,
                n => n == Some(o.item.stage()),
            };
            s += &format!(
                "\n  {} {} {} Cr. {}{}",
                k.id,
                o.item.stage(),
                o.price,
                if c.owns_standard(o.item) { "owned" } else { "-" },
                if on && c.graded_of(k.id).is_none() { " fitted" } else { "" }
            );
        }
        for p in c.parts.iter().filter(|p| p.make.is_some()) {
            s += &format!(
                "\n  #{} {}{}",
                p.id,
                p.serial().unwrap_or_default(),
                if c.graded_on.contains(&p.id) { " fitted" } else { "" }
            );
        }
        Ok(s)
    }
}

impl crate::Game {
    /// The parts shop, opened at its first use.
    pub(crate) fn open_shop(&mut self) -> Result<(), String> {
        if self.shop.is_none() {
            let c = &self.session.controls;
            let rally = c.title_events && c.ai_lines;
            let stages = c.maker_stages;
            self.shop = Some(Shop::open(&self.session.roots)?.rally_tires(rally).maker_stages(stages));
        }
        // (with the graded parts switched off GT2's own are all there is, its turbos and NA tunes among them)
        let on = self.session.controls.engine_vendors && self.session.controls.graded_parts;
        let makers = on && self.session.controls.part_makers;
        let traction = self.session.controls.traction_on;
        let one_offs = on && self.session.controls.one_offs;
        let kinds = self.session.controls.part_kinds && self.session.controls.graded_parts;
        let revs = self.session.controls.generation >= crate::pad::REV_PARTS;
        let of = |s: Shop| s.engine_vendors(on).part_makers(makers).traction_on(traction).one_offs(one_offs).part_kinds(kinds).rev_parts(revs);
        self.shop = self.shop.take().map(of);
        Ok(())
    }

    /// The parts GT2 gives with a car, given to the newest car. A failure is logged only:
    /// the car is bought either way.
    pub(crate) fn give_included_parts(&mut self) {
        let Some(at) = self.garage.cars.len().checked_sub(1) else { return };
        self.give_included_to(at);
    }

    /// [`Game::give_included_parts`] for car `at`.
    pub(crate) fn give_included_to(&mut self, at: usize) {
        let given = self.open_shop().and_then(|()| match &self.shop {
            Some(shop) => self.garage.give_included(shop, at).map_err(|e| e.to_string()),
            None => Ok(0),
        });
        match given {
            Ok(0) => {}
            Ok(n) => self.events.push(crate::GameEvent::Said(format!("garage: {n} parts came with the car"))),
            Err(e) => self.events.push(crate::GameEvent::Said(format!("garage: the parts that come with the car: {e}"))),
        }
    }

    /// A `garage part ...` step: the shop opened at the first one, the step done on the current car, and the
    /// garage saved when it changed.
    pub(crate) fn part_step(&mut self, step: &str, now: f64) {
        if let Err(e) = self.open_shop() {
            return self.events.push(crate::GameEvent::Said(format!("garage part: {e}")));
        }
        let Some(shop) = &self.shop else { return };
        match self.garage.part_step(shop, step) {
            Ok((said, changed)) => {
                self.events.push(crate::GameEvent::Said(format!("garage part: {said}")));
                if changed {
                    self.garage_changed(true, now);
                }
            }
            Err(e) => self.events.push(crate::GameEvent::Said(format!("garage part: {e}"))),
        }
    }
}
