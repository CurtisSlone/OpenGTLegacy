//! SplitMix64 (Steele, Lea and Flood): a small 64-bit generator for draws that only need to be the same on every
//! run and machine. Each caller keeps its own state and seeding.

/// The state's step (the golden-ratio constant).
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// The output mix of one value (SplitMix64's finalizer).
#[inline]
pub fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// One draw: moves `state` on by one step and returns the mixed state.
#[inline]
pub fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(GAMMA);
    mix(*state)
}

#[cfg(test)]
mod tests;
