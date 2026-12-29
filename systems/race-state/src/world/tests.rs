use super::{Kind, MAX_VIEWS, RaceWorld, WorldError};
use crate::components::{Shot, ShotKind};

#[test]
fn a_world_has_a_row_per_car_and_per_view() {
    let w = RaceWorld::new(6, 2).unwrap();
    assert_eq!((w.car_count(), w.view_count()), (6, 2));
    for n in [
        w.physics.motion.len(),
        w.physics.progress.len(),
        w.physics.look.len(),
        w.physics.sound.len(),
        w.physics.contact.len(),
        w.physics.wheel_effects.len(),
        w.physics.feel.len(),
        w.race.standing.len(),
        w.vehicle.body.len(),
    ] {
        assert_eq!(n, 6);
    }
    assert_eq!(
        (w.input.controls.len(), w.camera.shot.len(), w.camera.mirror.len()),
        (2, 2, 2)
    );
    assert!(w.camera.shot.rows.iter().all(Option::is_none));
    let cars: Vec<_> = w.cars().collect();
    assert_eq!(cars.len(), 6);
    assert_eq!((cars[5].kind, w.row(cars[5])), (Kind::Car, Some(5)));
    assert_eq!(w.views().map(|v| w.row(v)).collect::<Vec<_>>(), vec![Some(0), Some(1)]);
}

#[test]
fn rows_outside_the_world_are_not_found() {
    let w = RaceWorld::new(2, 1).unwrap();
    assert_eq!(w.row(crate::Entity::new(Kind::Car, 2, 0)), None);
    assert_eq!(w.row(crate::Entity::new(Kind::View, 1, 0)), None);
    assert_eq!(w.row(crate::Entity::new(Kind::Car, 0, 1)), None);
}

#[test]
fn more_views_than_players_is_an_error() {
    assert_eq!(
        RaceWorld::new(2, MAX_VIEWS + 1),
        Err(WorldError::TooManyViews(MAX_VIEWS + 1))
    );
    assert!(RaceWorld::new(2, MAX_VIEWS).is_ok());
}

#[test]
fn a_system_writes_its_group_while_reading_the_others() {
    let mut w = RaceWorld::new(2, 1).unwrap();
    w.physics.motion.rows[1].position = [10.0, 0.5, -3.0];
    w.race.standing.rows[1].place = 1;
    // the camera's step: its own columns mutably, the cars shared, in plain borrows
    let (cars, standing, shots) = (&w.physics.motion, &w.race.standing, &mut w.camera.shot);
    let leader = standing.rows.iter().position(|s| s.place == 1).unwrap();
    let target = cars.rows[leader].position;
    shots.rows[0] = Some(Shot {
        eye: [target[0], target[1] + 2.0, target[2] + 6.0],
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        fov_y: 0.8,
        shift: [0.0, 0.0],
        x_scale: 1.0,
        lod_zoom: 1.0,
        kind: ShotKind::Chase(0),
        target: 1,
        cut: true,
    });
    assert_eq!(w.camera.shot.rows[0].map(|s| s.eye), Some([10.0, 2.5, 3.0]));
}
