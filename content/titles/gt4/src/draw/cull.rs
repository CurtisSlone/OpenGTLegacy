//! Which faces of a model set's shapes GT4 culls (GT4CULL).
//!
//! GT4's model programs (CORE.GT4; the handlers read from the program's table at 0x6AABD0, gt4-decomp names, facts
//! only): `ModelSet2::begin` turns culling on (pglEnable PGL_CAP_CULL_FACE) and leaves the culled face as the
//! context has it, the back (PGL_CULL_BACK, the context's initial value). Op 0x2D turns culling on, 0x2E off; 0x4E
//! culls the back face, 0x4F the front; 0x40 swaps them. Every model starts from that entry state (the programs turn
//! back what they change: 0x2D / 0x2E and 0x4E / 0x4F come in pairs on every course). A draw under a mirroring
//! matrix (ops 0x0F load, 0x10 multiply, 0x12 scale with a negative determinant; GT4 sets 0x4F around such draws)
//! culls the other face in the shape's own frame, where the records keep the faces.
//!
//! [`shape_culls`] walks every branch of every model's program (each switch case and its default, each LOD level)
//! and gathers per shape how it is drawn; [`Cull::of_bits`] turns that into one rule per shape: back faces culled,
//! front faces culled, or both sides drawn (drawn unculled somewhere, or culled one way here and the other way
//! there). A shape no branch draws has no rule.

use std::collections::HashSet;

use super::mdls::{self, Set, u16at};
use super::walk::program_start;

/// A shape drawn with its back faces culled (in its own frame).
pub const BACK: u8 = 1;
/// A shape drawn with its front faces culled (in its own frame).
pub const FRONT: u8 = 2;
/// A shape drawn with culling off.
pub const UNCULLED: u8 = 4;

/// How a shape's faces show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cull {
    /// Only the front faces show (single sided, the stored winding).
    Back,
    /// Only the back faces show (single sided with the winding turned round).
    Front,
    /// Both sides show.
    Both,
}

impl Cull {
    /// [`shape_culls`]'s bits as one rule: back only or front only culls; anything else (drawn unculled somewhere,
    /// or culled both ways) shows both sides. None: never drawn.
    pub fn of_bits(b: u8) -> Option<Cull> {
        match b {
            0 => None,
            BACK => Some(Cull::Back),
            FRONT => Some(Cull::Front),
            _ => Some(Cull::Both),
        }
    }

    /// Single sided (back or front culled).
    pub fn single(self) -> bool {
        self != Cull::Both
    }
}

/// The 3 x 3 part of a matrix op's floats mirrors: op 0x12 (scale) when the product of its three floats is
/// negative, ops 0x0F / 0x10 when the determinant of the first three rows' first three floats is.
fn op_mirrors(d: &[u8], o: usize, op: u8) -> bool {
    let f = |k: usize| {
        d.get(o + 1 + 4 * k..o + 5 + 4 * k)
            .map_or(1.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if op == 0x12 {
        return f(0) * f(1) * f(2) < 0.0;
    }
    let r = |i: usize| [f(4 * i), f(4 * i + 1), f(4 * i + 2)];
    let (a, b, c) = (r(0), r(1), r(2));
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]) < 0.0
}

/// One walk state: (position, culling on, front culled, the matrix stack's mirror signs: the top is whether the
/// current matrix mirrors).
type State = (usize, bool, bool, Vec<bool>);

/// Per shape of the set, how its draws cull ([`BACK`] | [`FRONT`] | [`UNCULLED`]; 0: never drawn), in the shape's
/// own frame, over every branch of every model's program. A program that runs into an op it does not know ends
/// that branch there.
pub fn shape_culls(set: &Set) -> Vec<u8> {
    let d = &set.bytes;
    let mut bits = vec![0u8; set.m.shapes.len()];
    let u16o = |o: usize| u16at(d, o).map_or(0, usize::from);
    for model in 0..usize::from(set.m.models) {
        let Ok(start) = program_start(set, model) else { continue };
        let mut stack: Vec<State> = vec![(start, true, false, vec![false])];
        let mut seen: HashSet<State> = HashSet::new();
        while let Some((mut o, mut on, mut front, mut mir)) = stack.pop() {
            for _ in 0..1_000_000 {
                if !seen.insert((o, on, front, mir.clone())) {
                    break;
                }
                let Some(&op) = d.get(o) else { break };
                let Ok(n) = mdls::op_len(d, o) else { break };
                let mut next = o + n;
                match op {
                    0x00 => break,
                    0x2D => on = true,
                    0x2E => on = false,
                    0x4E => front = false,
                    0x4F => front = true,
                    0x40 => front = !front,
                    0x0C => mir.push(mir.last().copied().unwrap_or(false)),
                    0x0D => {
                        if mir.len() > 1 {
                            mir.pop();
                        }
                    }
                    0x0F | 0x10 | 0x12 => {
                        let neg = op_mirrors(d, o, op);
                        if let Some(t) = mir.last_mut() {
                            *t = if op == 0x0F { neg } else { *t != neg };
                        }
                    }
                    0x04 | 0x05 => {
                        let shape = if op == 0x04 {
                            d.get(o + 1).map_or(usize::MAX, |&b| usize::from(b))
                        } else {
                            u16at(d, o + 1).map_or(usize::MAX, usize::from)
                        };
                        let flip = front != mir.last().copied().unwrap_or(false);
                        if let Some(b) = bits.get_mut(shape) {
                            *b |= if !on {
                                UNCULLED
                            } else if flip {
                                FRONT
                            } else {
                                BACK
                            };
                        }
                    }
                    0x08 => next = o + 1 + d.get(o + 1).map_or(0, |&b| usize::from(b)),
                    0x09 => next = o + 1 + u16o(o + 1),
                    0x07 => {
                        let levels = d.get(o + 17).copied().unwrap_or(0).max(1);
                        for k in 0..usize::from(levels) {
                            let p = o + 18 + 2 * k;
                            stack.push((p + u16o(p), on, front, mir.clone()));
                        }
                        break;
                    }
                    0x06 | 0x4D => {
                        for k in 0..d.get(o + 3).map_or(0, |&c| usize::from(c)) {
                            let p = o + 4 + 2 * k;
                            stack.push((p + u16o(p), on, front, mir.clone()));
                        }
                        stack.push((next, on, front, mir.clone()));
                        break;
                    }
                    _ => {}
                }
                o = next;
            }
        }
    }
    bits
}

/// Per shape, its rule ([`Cull::of_bits`] of [`shape_culls`]).
pub fn shape_rules(set: &Set) -> Vec<Option<Cull>> {
    shape_culls(set).into_iter().map(Cull::of_bits).collect()
}

#[cfg(test)]
mod tests;
