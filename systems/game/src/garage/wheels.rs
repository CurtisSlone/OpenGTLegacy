//! GT2's wheels in GT Auto: the wheels its shops sell for a GT2 car, at GT2's one price, bought
//! and fitted in one go (`cardb::wheels`). As in GT2 a wheel is no part: the car's value stays, and one taken off is
//! gone. The wheel is in the car's set-up block.

use menu::gtauto::State;
use menu::gtauto::wheels::Wheel as Line;
use cardb::setup;
use cardb::wheels::{self, Key, PRICE};

use super::shop::{Refusal, Shop};
use super::{Garage, OwnedCar};

impl OwnedCar {
    /// The shop's wheel on it (None: its own).
    pub fn wheel(&self) -> Option<u32> {
        self.gt2_code()?;
        wheels::fitted(&setup::decode(self.setup.as_ref()?))
    }
}

/// `EN 004`: a wheel by its picture's letters and number.
fn name(k: &Key) -> String {
    format!("{} {:03}", k.maker.to_uppercase(), k.number)
}

/// `Silver, 5 bolts`
fn sub(k: &Key) -> String {
    let color = match k.finish {
        's' => "Silver",
        'w' => "White",
        'g' => "Gold",
        'b' => "Black",
        'r' => "Red",
        'u' => "Blue",
        'y' => "Yellow",
        'z' => "Bronze",
        't' => "Dark gray",
        'm' => "Dark",
        'c' | 'v' => "Light gray",
        _ => "Other",
    };
    match k.bolts {
        Some(n) => format!("{color}, {n} bolts"),
        None => color.to_string(),
    }
}

/// `EN 004, silver, 5 bolts`
pub fn text(id: u32) -> String {
    wheels::key_of(id).map_or_else(|| "another wheel".into(), |k| format!("{}, {}", name(&k), sub(&k).to_lowercase()))
}

/// The shop's wheel on car `c`: its name, and its color and bolts.
pub fn on_car(c: &OwnedCar) -> Option<(String, String)> {
    let k = wheels::key_of(c.wheel()?)?;
    Some((name(&k), sub(&k)))
}

/// Does GT Auto show car `c` a wheels line, and why none can be had (GT2's shops refuse eight cars).
pub fn offered(c: &OwnedCar) -> Option<Result<(), &'static str>> {
    let code = c.gt2_code()?;
    Some(if wheels::refuses(code) { Err("No wheels are sold for this car.") } else { Ok(()) })
}

/// The sheet's wheels for car `c`: its own, then the shops' (none: they have none for it).
pub fn lines(shop: &Shop, g: &Garage, c: &OwnedCar) -> Vec<Line> {
    if offered(c) != Some(Ok(())) {
        return Vec::new();
    }
    let on = c.wheel();
    let held = g.progress.credits;
    let sale = if held < PRICE {
        let more = menu::dealers::buy::credits_text(PRICE - held);
        State::Blocked(format!("Not enough credits: {more} more needed."))
    } else {
        State::ForSale
    };
    let own = Line {
        id: 0,
        key: String::new(),
        maker: "Original".into(),
        name: "Original wheels".into(),
        sub: "As the car came".into(),
        state: if on.is_none() { State::Fitted } else { State::Owned },
        price: 0,
    };
    let sold = wheels::sold(shop.rows()).into_iter().filter_map(|w| {
        let k = wheels::key_of(w.id)?;
        Some(Line {
            id: w.id,
            key: k.to_string(),
            maker: k.maker.to_uppercase(),
            name: name(&k),
            sub: sub(&k),
            state: if on == Some(w.id) { State::Fitted } else { sale.clone() },
            price: PRICE,
        })
    });
    std::iter::once(own).chain(sold).collect()
}

impl Garage {
    /// Buys the shops' wheel `id` for car `car` and fits it (0: the car's own back, for nothing). Returns the price.
    pub fn buy_wheel(&mut self, shop: &Shop, car: usize, id: u32) -> Result<i64, Refusal> {
        let c = self.cars.get(car).ok_or(Refusal::NoCar)?;
        let no = || Refusal::NotOffered("That wheel".into());
        let code = c.gt2_code().filter(|code| !wheels::refuses(*code)).ok_or_else(no)?;
        let on = c.wheel().unwrap_or(0);
        if id == on {
            return Err(Refusal::Owned("That wheel".into()));
        }
        let row = match id {
            0 => None,
            _ => Some(wheels::sold(shop.rows()).iter().find(|w| w.id == id).ok_or_else(no)?.row),
        };
        let price = if id == 0 { 0 } else { PRICE };
        let held = self.progress.credits;
        if held < price {
            return Err(Refusal::Credits { price, held });
        }
        let mut t = shop.work(c)?.tune;
        wheels::fit(shop.rows(), code, &mut t, row)?;
        self.progress.spend(price).map_err(Refusal::Data)?;
        self.cars[car].setup = Some(setup::encode(&t));
        Ok(price)
    }
}
