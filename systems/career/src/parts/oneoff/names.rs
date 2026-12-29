//! The names of the one-offs: two plain words of the game's own lists ("Copper Lantern"), said with the maker's name. A
//! career goes through them in an order of its own and never has one twice.

/// How many words each list has.
const N: usize = 40;

/// The last period with a name left is the one before this (16,000 days).
const PERIODS: u32 = (N * N) as u32;

const FIRST: [&str; N] = [
    "Amber", "Borrowed", "Brass", "Breezy", "Candid", "Chalky", "Cobbled", "Copper", "Curly", "Dapper", "Dusty", "Sheepish",
    "Faded", "Freckled", "Wintry", "Gentle", "Hollow", "Bashful", "Knotted", "Linen", "Lopsided", "Mellow", "Mended", "Misty",
    "Modest", "Mossy", "Drowsy", "Oaken", "Patient", "Pewter", "Weathered", "Polished", "Restless", "Rumpled", "Salted", "Spotted",
    "Stubborn", "Tidy", "Walnut", "Woolen",
];

const SECOND: [&str; N] = [
    "Apron", "Barrel", "Basket", "Bellows", "Blanket", "Broom", "Doormat", "Colander", "Cupboard", "Drawer", "Fiddle", "Gander",
    "Hammock", "Hinge", "Hopscotch", "Bucket", "Ladder", "Lantern", "Magpie", "Mitten", "Napkin", "Orchard", "Paddle", "Pantry",
    "Pickle", "Pillow", "Puddle", "Quilt", "Rafter", "Rooster", "Satchel", "Shovel", "Ladle", "Stool", "Teapot", "Thimble",
    "Trellis", "Turnip", "Umbrella", "Windmill",
];

/// The name's number of `period` (None: all are used). Every block of 40 periods has each first word once in an order
/// of its own, and the second words move on by one each block, so no pair comes twice.
pub fn number(period: u32, draw: &dyn Fn(&str) -> u64) -> Option<u16> {
    if period >= PERIODS {
        return None;
    }
    let (block, k) = (period as usize / N, period as usize % N);
    let shuffled = |w: &str| {
        let mut v: Vec<usize> = (0..N).collect();
        for i in (1..N).rev() {
            v.swap(i, (draw(&format!("one-off {w} {i}")) % (i as u64 + 1)) as usize);
        }
        v
    };
    let first = *shuffled(&format!("names {block}")).get(k)?;
    let second = *shuffled("names").get((first + block) % N)?;
    u16::try_from(first * N + second).ok()
}

/// The name of `number`.
pub fn name(number: u16) -> Option<String> {
    let n = usize::from(number);
    Some(format!("{} {}", FIRST.get(n / N)?, SECOND.get(n % N)?))
}

#[cfg(test)]
mod tests;
