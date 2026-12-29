use super::*;
use crate::guide::CourseGuide;
use crate::look::Title;

fn guide() -> CourseGuide {
    CourseGuide::from_physics(&crate::guide::tests::physics(), Title::Gt2.look())
}

#[test]
fn every_layer_draws_what_the_record_holds() {
    let g = guide();
    for layer in CourseLayer::ALL {
        let (b, legend, _) = CourseOverlay::geometry(&g, layer);
        assert!(b.indices.iter().all(|&i| (i as usize) < b.vertices.len()), "{layer:?}");
        assert_eq!(b.indices.len() % 3, 0);
        match layer {
            // no walls in the test record and no finished lines: nothing drawn, nothing listed
            CourseLayer::Walls | CourseLayer::DiscLines => assert!(b.indices.is_empty() && legend.is_empty()),
            _ => assert!(!b.indices.is_empty(), "{layer:?} drew nothing"),
        }
    }
    // surfaces: two codes, no meaning in a GT2 record
    let (_, legend, _) = CourseOverlay::geometry(&g, CourseLayer::Surfaces);
    assert_eq!(legend.len(), 2);
    assert!(legend[0].label.contains("no meaning"));
    // the pit: the flagged triangle (GT2's bit 2) and the record's pit line
    let (b, legend, _) = CourseOverlay::geometry(&g, CourseLayer::Pit);
    assert_eq!(
        legend.iter().find(|r| r.label == "pit lane road").map(|r| r.count),
        Some(1)
    );
    assert!(legend.iter().any(|r| r.label.starts_with("pit lane (AI line kind 3")));
    assert!(b.vertices.iter().all(|v| v.color == [255, 120, 0, 255]));
    // sectors: the start / finish line and the logger set
    let (_, legend, _) = CourseOverlay::geometry(&g, CourseLayer::Sectors);
    let labels: Vec<&str> = legend.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["timing: start / finish", "sector set 0: Logger"]);
    // with finished lines: those as the AI lines, the disc's in their own layer
    let mut g = g;
    g.raced = vec![GuideLine { points: vec![[0.0, 2.0, 0.0], [9.0, 2.0, 0.0]], ..g.lines[0].clone() }];
    let (b, legend, _) = CourseOverlay::geometry(&g, CourseLayer::AiLines);
    assert_eq!((b.vertices.len(), legend[0].label.as_str()), (6, "kind 6: racing line"));
    let (_, legend, _) = CourseOverlay::geometry(&g, CourseLayer::DiscLines);
    assert_eq!((legend.len(), legend[0].label.as_str()), (2, "kind 6: racing line, the disc's"));
}

#[test]
fn the_gt2_map_frame_puts_texel_48_at_the_origin() {
    let f = Title::Gt2.look().course_map_frame().unwrap();
    assert_eq!(map_to_world(f, 48.0, 48.0), (0.0, 0.0));
    let (x, z) = map_to_world(f, 96.0, 0.0);
    assert!((x - 1206.18).abs() < 0.1 && (z + 1206.18).abs() < 0.1);
    assert!(Title::Gt1.look().course_map_frame().is_none());
    assert!(Title::Gt3.look().course_map_frame().is_none());
}

#[test]
fn overlays_add_one_item_after_the_drawable_with_the_exposure_undone() {
    use engine_render::{Camera, MaterialId};
    struct Ids(u32);
    impl Renderer for Ids {
        fn info(&self) -> engine_render::DeviceInfo {
            engine_render::DeviceInfo {
                name: "ids".into(),
                backend: "none".into(),
                software: true,
                driver: String::new(),
            }
        }
        fn create_texture(
            &mut self,
            _: &engine_render::Image,
            _: bool,
        ) -> Result<engine_render::TextureId, engine_render::RenderError> {
            Ok(engine_render::TextureId::from_raw(0))
        }
        fn create_material(&mut self, _: &MaterialDesc) -> Result<MaterialId, engine_render::RenderError> {
            Ok(MaterialId::from_raw(0))
        }
        fn create_mesh(&mut self, _: &MeshData) -> Result<MeshId, engine_render::RenderError> {
            self.0 += 1;
            Ok(MeshId::from_raw(self.0))
        }
        fn clear_resources(&mut self) {}
        fn create_target(&mut self, _: u32, _: u32) -> Result<engine_render::TargetId, engine_render::RenderError> {
            Ok(engine_render::TargetId::from_raw(0))
        }
        fn render(
            &mut self,
            _: engine_render::TargetId,
            _: &engine_render::Frame<'_>,
        ) -> Result<(), engine_render::RenderError> {
            Ok(())
        }
        fn render_overlay(
            &mut self,
            _: engine_render::TargetId,
            _: &engine_render::Overlay<'_>,
        ) -> Result<(), engine_render::RenderError> {
            Ok(())
        }
        fn read_rgba(&mut self, _: engine_render::TargetId) -> Result<Vec<u8>, engine_render::RenderError> {
            Ok(Vec::new())
        }
        fn target_texture(
            &mut self,
            _: engine_render::TargetId,
        ) -> Result<engine_render::TextureId, engine_render::RenderError> {
            Ok(engine_render::TextureId::from_raw(0))
        }
    }
    let g = guide();
    let mut r = Ids(0);
    let walls = CourseOverlay::new(&mut r, &g, CourseLayer::Walls).unwrap();
    let lines = CourseOverlay::new(&mut r, &g, CourseLayer::AiLines).unwrap();
    assert!(!walls.draws() && lines.draws());
    let base = Drawable {
        frame: crate::FrameLook {
            exposure: Some(2.0),
            ..crate::FrameLook::default()
        },
        ..Drawable::default()
    };
    let cam = Camera {
        eye: [0.0, 10.0, 0.0],
        target: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.8,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    };
    let s = Scene::decorated(&base, cam, &[&walls, &lines]);
    assert_eq!(s.items().len(), 1);
    assert_eq!(s.items()[0].tint, [0.5, 0.5, 0.5, 1.0]);
}
