//! Units of power. Code holds power in watts; everything shown or written by a person is in hp.

/// Watts in one hp.
pub const W_PER_HP: f64 = 745.7;

/// Watts in one PS (metric horsepower), the unit some discs store power in. Only for reading a disc's stored value.
pub const W_PER_DISC_PS: f64 = 735.498_75;

/// A power in hp.
pub fn hp(watts: f64) -> f64 {
    watts / W_PER_HP
}

/// A power in whole hp, as it is shown and as an entry rule compares it (never below 0).
pub fn whole_hp(watts: f64) -> i64 {
    hp(watts).round().max(0.0) as i64
}

/// A disc's stored power in PS, in watts.
pub fn disc_ps_w(ps: f64) -> f64 {
    ps * W_PER_DISC_PS
}

/// A disc's stored power limit in whole PS, in whole hp: the hp shown for a car of exactly that many PS.
pub fn disc_ps_limit_hp(ps: i64) -> i64 {
    whole_hp(disc_ps_w(ps as f64))
}

#[cfg(test)]
mod tests;
