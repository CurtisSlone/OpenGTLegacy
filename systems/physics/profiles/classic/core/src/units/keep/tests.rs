use super::*;
use engine_storage::keep::written;

#[test]
fn quantities_and_their_parts_come_back() {
    let was = Transform::<Q12, PhysLen> {
        rotation: [[Q12(4096), Q12(0), Q12(-1)], [Q12(1), Q12(2), Q12(3)], [Q12(i32::MIN), Q12(i32::MAX), Q12(7)]],
        translation: Vec3 { x: PhysLen(5), y: PhysLen(-5), z: PhysLen(i32::MIN) },
    };
    let bytes = written(&was);
    let mut now = Transform::<Q12, PhysLen>::default();
    let mut i = In::new(&bytes).unwrap();
    now.get(&mut i).unwrap();
    i.end().unwrap();
    assert_eq!(now, was);
    assert!(i.lacks.is_empty() && i.unknown.is_empty());
}

#[test]
fn a_part_of_another_kind_is_refused() {
    let bytes = written(&Vec3 { x: 1.5f64, y: 0.0, z: 0.0 });
    let mut v = Vec3::<PhysLen>::default();
    let mut i = In::new(&bytes).unwrap();
    assert!(matches!(v.get(&mut i), Err(Why::Kind(_))));
}

#[test]
fn the_shape_names_the_number_inside() {
    let mut s = Shape::default();
    assert_eq!(Vec3::<PhysLen>::shape(&mut s), "Vec3<i32>");
    let basis = Basis::<Q12>::shape(&mut s);
    assert!(basis.starts_with("Basis<") && !basis.contains("Q12"), "{basis}");
}
