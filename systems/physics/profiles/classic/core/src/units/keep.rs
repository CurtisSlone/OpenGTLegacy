//! The saved form of the quantities: a quantity is written as the number inside it, a vector, basis, transform or
//! curve as its named parts.

use super::*;
use engine_storage::keep::{In, Keep, Out, Shape, Why};
use engine_storage::keep_inside;

keep_inside!(
    PhysLen, CourseLen, CourseDistanceQ, SpeedQ12, Mph100, Ang4096, YawRate128, Dt1616, Q12, ForceQ4, TorqueQ4, MassQ4,
    EngineSpeedQ12, AxleSpinQ12, BoostQ12, PedalQ12, Rpm, Unproven, ClockUnits, RaceTimeMs, Fields,
);

/// [`Keep`] for a generic struct of named parts: `Name<T> { part, part }`.
macro_rules! keep_parts {
    ($($t:ident<$($g:ident),+> { $($f:ident),+ $(,)? })*) => {$(
        impl<$($g: Keep + Default),+> Keep for $t<$($g),+> {
            fn put(&self, o: &mut Out) {
                o.fields(<[&str]>::len(&[$(stringify!($f)),+]) as u16);
                $(o.field(stringify!($f), &self.$f);)+
            }
            fn get(&mut self, i: &mut In<'_>) -> Result<(), Why> {
                i.fields(&[$(stringify!($f)),+], &mut |k, i| {
                    let mut all: Vec<&mut dyn Get> = vec![$(&mut self.$f),+];
                    all.swap_remove(k).get_dyn(i)
                })
            }
            fn shape(s: &mut Shape) -> String {
                format!(concat!(stringify!($t), "<{}>"), [$($g::shape(s)),+].join(", "))
            }
        }
    )*};
}
/// [`Keep::get`] behind a pointer, so parts of different types sit in one list.
trait Get {
    fn get_dyn(&mut self, i: &mut In<'_>) -> Result<(), Why>;
}
impl<T: Keep> Get for T {
    fn get_dyn(&mut self, i: &mut In<'_>) -> Result<(), Why> {
        self.get(i)
    }
}
keep_parts!(
    Vec3<Q> { x, y, z }
    Basis<F> { forward, lateral, up }
    Transform<F, L> { rotation, translation }
    Curve<X, Y> { points }
);

#[cfg(test)]
mod tests;
