//! What the dealers sell. One rule, [`sale`], read
//! by the Dealerships page and by the purchase itself, so a car shown with a price is a car that can be bought.
//!
//! A car of any title is for sale at the price in its own record
//! (`Car.description.price`, credits). A GT1 or GT3 car without one is sold at the price rule's ([`crate::price`]);
//! GT4's 28 cars at 0 stay off the dealers, as GT4 has them. What the records hold
//! that is not a price is left out by name:
//!
//! * GT1 gives its 28 special versions (its tuned and LM bodies no dealer of GT1 sells) 20,000 Cr. each, a 665 hp
//!   Castrol Supra GT and an old Silvia alike; no other GT1 car has that number.
//! * GT3 gives four road cars (three MX-5s, a Skyline) 10,000,000 Cr.; its dearest race car is 3,500,000.
//! * GT1 and GT4 write 0 for "not sold new".

use ovol::models::records::car::Description;

use crate::price::Computed;

/// GT1's number for its special versions, credits.
pub const GT1_PLACEHOLDER: u32 = 20_000;
/// GT3's number for the road cars it does not sell, credits.
pub const GT3_PLACEHOLDER: u32 = 10_000_000;
/// The makers whose cars are prizes only.
pub const PRIZE_MAKERS: [&str; 2] = ["jay-leno", "nike"];

/// GT4's three-wheelers (the 1886 Motor Wagen, the Midget): the presenter refuses them, since GT2's physics need four
/// wheels, and the catalog has no track width to tell them by.
pub const THREE_WHEELERS: [&str; 2] = ["gt4-benz0001", "gt4-daih0017"];

/// Why a car is not for sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotForSale {
    /// A prize car (Jay Leno, Nike): never sold.
    Prize,
    /// A body of another car (a race body, GT1's arcade copies): that car is the one sold.
    Body,
    /// Its title does not sell it (GT4's cars at 0).
    NotSold,
    /// Its record has no price, and the rule has none for it.
    NoPrice,
    /// Its record has a number that is not a price (see the module's text).
    Placeholder,
    /// Its record has too little to drive it (no mass; the Arcade leaves it out too), or it has three wheels.
    NotDrivable,
}

impl NotForSale {
    /// The reason as the player reads it.
    pub fn text(self) -> &'static str {
        match self {
            NotForSale::Prize => "Not for sale. It is a prize car.",
            NotForSale::Body => "Not for sale. It is a body of another car.",
            NotForSale::NotSold => "Not for sale. GT4 does not sell it.",
            NotForSale::NoPrice | NotForSale::Placeholder => "Not for sale. It has no price yet.",
            NotForSale::NotDrivable => "Not for sale. It cannot be driven yet.",
        }
    }
}

/// Whether a car is for sale: its price in credits, or why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sale {
    For(u32),
    Not(NotForSale),
}

impl Sale {
    pub fn price(self) -> Option<u32> {
        match self {
            Sale::For(p) => Some(p),
            Sale::Not(_) => None,
        }
    }
}

/// What a car of title `title` with description `d` is worth new, for selling it: its record's price, whoever sells
/// it (a prize car sells too). None: the record has no price, or a number that
/// is not one.
pub fn worth(title: &str, d: &Description) -> Option<u32> {
    d.price
        .filter(|p| *p != 0 && !matches!((title, *p), ("gt1", GT1_PLACEHOLDER) | ("gt3", GT3_PLACEHOLDER)))
}

/// Whether the car `id` of title `title` (`gt1` .. `gt4`) with description `d` and the catalog's mass is for sale; `rule` is the price
/// rule's price for it, when it has none of its own.
/// The one place this is decided.
pub fn sale(title: &str, id: &str, d: &Description, mass_kg: Option<f64>, rule: Option<&Computed>) -> Sale {
    if d.maker.as_deref().is_some_and(|m| PRIZE_MAKERS.contains(&m)) {
        return Sale::Not(NotForSale::Prize);
    }
    if d.variant_of.is_some() {
        return Sale::Not(NotForSale::Body);
    }
    if title == "gt4" && d.price == Some(0) {
        return Sale::Not(NotForSale::NotSold);
    }
    match (worth(title, d).or(rule.map(|r| r.price)), d.price) {
        (None, None | Some(0)) => Sale::Not(NotForSale::NoPrice),
        (None, Some(_)) => Sale::Not(NotForSale::Placeholder),
        (Some(_), _) if mass_kg.is_none() || THREE_WHEELERS.contains(&id) => Sale::Not(NotForSale::NotDrivable),
        (Some(p), _) => Sale::For(p),
    }
}

#[cfg(test)]
mod tests;
