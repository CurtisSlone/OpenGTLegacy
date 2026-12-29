use super::*;
use crate::FrameLook;
use engine_render::{DeviceInfo, Image, Layer, RenderError, TargetId, TextureId};

/// A renderer that keeps what it is given (ids by count) and draws nothing.
#[derive(Default)]
struct Keep {
    materials: Vec<MaterialDesc>,
    meshes: Vec<MeshData>,
}

impl Renderer for Keep {
    fn info(&self) -> DeviceInfo {
        DeviceInfo {
            name: "keep".into(),
            backend: "none".into(),
            software: true,
            driver: String::new(),
        }
    }
    fn create_texture(&mut self, _: &Image, _: bool) -> Result<TextureId, RenderError> {
        Ok(TextureId::from_raw(0))
    }
    fn create_material(&mut self, m: &MaterialDesc) -> Result<MaterialId, RenderError> {
        self.materials.push(m.clone());
        Ok(MaterialId::from_raw(self.materials.len() as u32 - 1))
    }
    fn create_mesh(&mut self, m: &MeshData) -> Result<MeshId, RenderError> {
        self.meshes.push(m.clone());
        Ok(MeshId::from_raw(self.meshes.len() as u32 - 1))
    }
    fn clear_resources(&mut self) {}
    fn create_target(&mut self, _: u32, _: u32) -> Result<TargetId, RenderError> {
        Ok(TargetId::from_raw(0))
    }
    fn render(&mut self, _: TargetId, _: &Frame<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn render_overlay(&mut self, _: TargetId, _: &engine_render::Overlay<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn read_rgba(&mut self, _: TargetId) -> Result<Vec<u8>, RenderError> {
        Ok(Vec::new())
    }
    fn target_texture(&mut self, _: TargetId) -> Result<TextureId, RenderError> {
        Ok(TextureId::from_raw(0))
    }
}

fn item(mesh: u32, x: f32, layer: Layer) -> DrawItem {
    let mut transform = mat4_identity();
    transform[3][0] = x;
    DrawItem {
        layer,
        ..DrawItem::new(MeshId::from_raw(mesh), transform)
    }
}

/// A drawable of two scene items and a sky dome, asking for a light and an exposure.
fn base() -> Drawable {
    Drawable {
        items: vec![
            item(0, 1.0, Layer::Scene),
            item(1, 2.0, Layer::Sky),
            item(2, 3.0, Layer::Scene),
        ],
        follow_camera: vec![1],
        bounds: Some(([-20.0, 0.5, -10.0], [20.0, 1.5, 10.0])),
        triangles: 3,
        frame: FrameLook {
            light: Some(Light {
                toward: [0.0, 1.0, 0.0],
                color: [1.0; 3],
                ambient: [0.0; 3],
                ..Light::default()
            }),
            exposure: Some(2.0),
            background: Some([0.1, 0.2, 0.3]),
        },
        ..Drawable::default()
    }
}

fn camera() -> Camera {
    Camera {
        eye: [5.0, 6.0, 7.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.8,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    }
}

fn same(a: &DrawItem, b: &DrawItem) -> bool {
    a.mesh == b.mesh && a.transform == b.transform && a.tint == b.tint && a.layer == b.layer
}

#[test]
fn with_no_decorator_the_scene_is_the_drawables_own_frame() {
    let b = base();
    let s = Scene::decorated(&b, camera(), &[]);
    assert_eq!(s.items().len(), 3);
    assert!(same(&s.items()[0], &b.items[0]) && same(&s.items()[2], &b.items[2]));
    // the sky dome moves to the eye
    assert_eq!(s.items()[1].transform[3][..3], [5.0, 6.0, 7.0]);
    assert_eq!(s.light, b.frame.light.unwrap());
    assert_eq!(s.exposure, 2.0);
    assert_eq!(s.clear, [0.1, 0.2, 0.3, 1.0]);
    // nothing asked: the defaults
    let plain = Scene::of(&Drawable::default(), camera());
    assert_eq!((plain.exposure, plain.clear), (1.0, DEFAULT_CLEAR));
    assert_eq!(plain.light, Light::default());
}

#[test]
fn the_studio_light_follows_the_camera() {
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
    let at = |eye: [f32; 3]| Camera {
        eye,
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.8,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    };
    let s = StudioLight {
        toward: [0.0, 0.0, 1.0],
        color: [0.5; 3],
        ambient: [0.5; 3],
        exposure: 1.0,
    };
    // straight back toward the viewer: toward the camera, wherever it is
    assert!(near(s.world_toward(&at([0.0, 0.0, 9.0])), [0.0, 0.0, 1.0]));
    assert!(near(s.world_toward(&at([9.0, 0.0, 0.0])), [1.0, 0.0, 0.0]));
    // up stays up; the camera's right from +z is +x, from +x it is -z
    let up = StudioLight {
        toward: [0.0, 1.0, 0.0],
        ..s
    };
    assert!(near(up.world_toward(&at([0.0, 0.0, 9.0])), [0.0, 1.0, 0.0]));
    let right = StudioLight {
        toward: [1.0, 0.0, 0.0],
        ..s
    };
    assert!(near(right.world_toward(&at([0.0, 0.0, 9.0])), [1.0, 0.0, 0.0]));
    assert!(near(right.world_toward(&at([9.0, 0.0, 0.0])), [0.0, 0.0, -1.0]));
    // as a decorator: the light set, the exposure 1, no items added
    let b = base();
    let sc = Scene::decorated(&b, at([0.0, 0.0, 9.0]), &[&s]);
    assert_eq!(sc.light.color, [0.5; 3]);
    assert!(near(sc.light.toward, [0.0, 0.0, 1.0]));
    assert_eq!(sc.exposure, 1.0);
    assert_eq!(sc.items().len(), Scene::of(&b, at([0.0, 0.0, 9.0])).items().len());
}

#[test]
fn decorators_add_without_changing_the_drawable() {
    let b = base();
    let before = b.clone();
    let mut r = Keep::default();
    let grid = GridOverlay::new(&mut r, &b, [1.0, 1.0, 0.0, 1.0]).unwrap();
    let light = CourseLight {
        light: Light {
            toward: [1.0, 0.0, 0.0],
            color: [0.5; 3],
            ambient: [0.25; 3],
            ..Light::default()
        },
        exposure: None,
        shadow: None,
    };
    let s = Scene::decorated(&b, camera(), &[&light, &grid]);
    // the drawable's items first and as they were; the grid after them
    let own = Scene::of(&b, camera());
    assert_eq!(s.items().len(), 4);
    assert!(s.items().iter().zip(own.items()).all(|(x, y)| same(x, y)));
    assert_eq!(s.items()[3].mesh, MeshId::from_raw(0));
    // the course light replaces the light and the exposure, not the background
    assert_eq!(s.light, light.light);
    assert_eq!(s.exposure, 1.0);
    assert_eq!(s.clear, own.clear);
    // the drawable is untouched
    assert_eq!(b.items.len(), before.items.len());
    assert!(b.items.iter().zip(&before.items).all(|(x, y)| same(x, y)));
    assert_eq!(b.frame, before.frame);
    // the grid: one unlit two-sided material, a flat mesh on the bounds' floor, 1 m lines over 40 m x 20 m
    assert_eq!(grid.step, 1.0);
    assert_eq!(r.materials.len(), 1);
    assert!(!r.materials[0].lit && r.materials[0].cull == Cull::None);
    let m = &r.meshes[0];
    assert!(m.vertices.iter().all(|v| v.position[1] == 0.5));
    assert_eq!(m.indices.len() as u32, m.ranges[0].count);
    assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
    assert_eq!(m.indices.len(), (41 + 21) * 6);
}

#[test]
fn car_state_decorators_use_what_the_drawable_offers() {
    use crate::{ItemVariant, Pass};
    let mut b = base();
    b.variants = vec![ItemVariant {
        item: 2,
        state: ItemState::Braking,
        mesh: MeshId::from_raw(9),
    }];
    let pass = MaterialDesc {
        lit: false,
        ..MaterialDesc::default()
    };
    b.passes = vec![Pass {
        item: 0,
        kind: PassKind::Reflection,
        mesh: MeshId::from_raw(8),
        material: pass,
        strength: 0.75,
    }];
    let before = b.clone();
    let row = LightRow {
        color: [0.0; 3],
        factor: 0.25,
    };
    let refl = CarReflection {
        fade: 0.5,
        ..CarReflection::own()
    };
    let s = Scene::decorated(&b, camera(), &[&CarLightRow { row }, &CarBraking, &refl]);
    // braking: item 2 drawn with its braking mesh, the others as they were
    assert_eq!(s.items().len(), 4);
    assert_eq!(s.items()[2].mesh, MeshId::from_raw(9));
    assert_eq!(s.items()[0].mesh, b.items[0].mesh);
    // the light row on the drawable's items only
    assert!(s.items()[..3].iter().all(|i| i.light_row == Some(row)));
    // the reflection: the pass mesh at item 0's place, its own material, tinted by strength x fade
    let r = &s.items()[3];
    assert_eq!((r.mesh, r.material, r.light_row), (MeshId::from_raw(8), None, None));
    assert_eq!(r.transform, s.items()[0].transform);
    assert_eq!(r.tint, [0.375, 0.375, 0.375, 1.0]);
    // the drawable is untouched, and with no decorator nothing of this shows
    assert!(b.items.iter().zip(&before.items).all(|(x, y)| same(x, y)));
    let plain = Scene::of(&b, camera());
    assert_eq!(plain.items().len(), 3);
    assert!(plain.items().iter().all(|i| i.light_row.is_none()));
    assert_eq!(plain.items()[2].mesh, b.items[2].mesh);
}

#[test]
fn a_grid_over_nothing_adds_nothing() {
    let mut r = Keep::default();
    let g = GridOverlay::new(&mut r, &Drawable::default(), [1.0; 4]).unwrap();
    let s = Scene::decorated(&Drawable::default(), camera(), &[&g]);
    assert!(s.items().is_empty() && r.meshes.is_empty());
}
