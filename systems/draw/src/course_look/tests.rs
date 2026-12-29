use super::*;

/// MIRROR: a box is left out only when it is wholly past one side of the picture.
#[test]
fn the_mirror_leaves_out_what_it_cannot_show() {
    let at = |x: f32, z: f32| ([x - 1.0, 0.0, z - 1.0], [x + 1.0, 2.0, z + 1.0]);
    let out = |x, z| outside(&engine_render::mat4_identity(), &at(x, z), [0.5, 0.13]);
    assert!(!out(0.0, -500.0), "far down the road");
    assert!(out(0.0, 50.0), "behind the eye");
    assert!(out(60.0, -100.0) && out(-60.0, -100.0), "beside the picture");
    assert!(!out(51.0, -100.0), "across its edge");
    assert!(!outside(&engine_render::mat4_identity(), &([-900.0; 3], [900.0; 3]), [0.5, 0.13]), "all round the eye");
}

#[test]
fn names_give_their_roles() {
    assert_eq!(
        role_of("section 012", ""),
        Some(Role::Section {
            section: 12,
            flat_of: None
        })
    );
    assert_eq!(
        role_of("section 012 flat", ""),
        Some(Role::Flat {
            section: 12,
            curved: usize::MAX
        })
    );
    assert_eq!(
        role_of("section 012 billboards", ""),
        Some(Role::OfSection { section: 12 })
    );
    let ex = "{\"psx\":{\"lod\":{\"beyond\":false,\"from\":50.0,\"gt2\":{\"keys\":[1,2],\"pos\":[1,2,3],\"sc\":4096},\"level\":1,\"to\":150.5}}}";
    assert_eq!(
        role_of("group 03 instance 007 level 1 (object 5, model 9)", ex),
        Some(Role::Object {
            group: 3,
            index: 7,
            band: Some(Band {
                from: 50.0,
                to: 150.5,
                beyond: false
            })
        })
    );
    assert_eq!(
        role_of("model billboard 03.007.02", ""),
        Some(Role::Object {
            group: 3,
            index: 7,
            band: None
        })
    );
    assert_eq!(role_of("glow 004.01", ""), Some(Role::OfSection { section: 4 }));
    assert_eq!(role_of("sky", ""), None);
}

/// A near level and the far one handing over at 100 cover each pixel once through the band.
#[test]
fn a_hand_over_is_complementary() {
    let near = Band {
        from: 0.0,
        to: 100.0,
        beyond: false,
    };
    let far = Band {
        from: 100.0,
        to: 300.0,
        beyond: true,
    };
    assert_eq!(lod_door(50.0, near), 1.0);
    assert_eq!(lod_door(50.0, far), 0.0);
    assert_eq!(lod_door(200.0, near), 0.0);
    assert_eq!(lod_door(200.0, far), 1.0);
    assert_eq!(lod_door(1e6, far), 1.0);
    for m in [86.0f32, 95.0, 100.0, 105.0, 114.0] {
        let (a, b) = (lod_door(m, near), lod_door(m, far));
        // the far level keeps thresholds under s, the near one the others (from s up)
        assert!(b > 0.0 && b < 1.0 && a < 0.0, "{m}: {a} {b}");
        assert!((-a - b).abs() < 1e-6, "{m}: {a} {b}");
    }
}

#[test]
fn the_camera_section_is_the_nearest_road_triangle() {
    let v = CourseView {
        road: vec![([0.0, 0.0, 0.0], 1), ([10.0, 0.0, 0.0], 2)],
        ..CourseView::default()
    };
    assert_eq!(v.camera_section([8.0, 2.0, 0.0]), Some(2));
    assert_eq!(v.camera_section([1.0, 2.0, 0.0]), Some(1));
}
