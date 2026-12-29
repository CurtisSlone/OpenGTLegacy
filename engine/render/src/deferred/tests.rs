use super::*;

fn info() -> DeviceInfo {
    DeviceInfo {
        name: "test".into(),
        backend: "Cpu".into(),
        software: true,
        driver: String::new(),
    }
}

#[test]
fn ids_follow_the_base_and_a_changed_renderer_is_refused() {
    let base = ResourceMark {
        textures: 3,
        materials: 1,
        meshes: 0,
    };
    let mut d = Deferred::new(info(), base);
    let img = Image {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    assert_eq!(d.create_texture(&img, false).unwrap().raw(), 3);
    assert_eq!(d.create_texture(&img, true).unwrap().raw(), 4);
    assert!(
        d.create_texture(
            &Image {
                rgba: vec![],
                ..img.clone()
            },
            false
        )
        .is_err()
    );
    assert_eq!(d.resource_mark().textures, 5);
    assert_eq!(d.len(), 2);
    // a renderer at another mark: refused, nothing created
    let mut other = Deferred::new(info(), ResourceMark::default());
    assert!(d.apply(&mut other).is_err());
    assert!(other.is_empty());
}
