use super::*;
use egui::TextureOptions;
use egui::epaint::{ColorImage, ImageDelta, Mesh, Vertex};
use egui::{Color32, Pos2, Rect};
use std::sync::Arc;

/// A renderer that only counts textures (no GPU).
#[derive(Default)]
struct Count {
    created: Vec<Image>,
    updates: Vec<(u32, u32, u32, Image)>,
}

impl Renderer for Count {
    fn info(&self) -> engine_render::DeviceInfo {
        engine_render::DeviceInfo {
            name: "count".into(),
            backend: "none".into(),
            software: true,
            driver: String::new(),
        }
    }
    fn create_texture(&mut self, image: &Image, _mips: bool) -> Result<TextureId, RenderError> {
        self.created.push(image.clone());
        Ok(TextureId::from_raw(self.created.len() as u32 - 1))
    }
    fn create_material(
        &mut self,
        _: &engine_render::MaterialDesc,
    ) -> Result<engine_render::MaterialId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn create_mesh(&mut self, _: &engine_render::MeshData) -> Result<engine_render::MeshId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn clear_resources(&mut self) {}
    fn create_target(&mut self, _: u32, _: u32) -> Result<engine_render::TargetId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn render(&mut self, _: engine_render::TargetId, _: &engine_render::Frame<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn render_overlay(
        &mut self,
        _: engine_render::TargetId,
        _: &engine_render::Overlay<'_>,
    ) -> Result<(), RenderError> {
        Ok(())
    }
    fn read_rgba(&mut self, _: engine_render::TargetId) -> Result<Vec<u8>, RenderError> {
        Ok(Vec::new())
    }
    fn target_texture(&mut self, _: engine_render::TargetId) -> Result<TextureId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn update_texture(&mut self, t: TextureId, x: u32, y: u32, image: &Image) -> Result<(), RenderError> {
        self.updates.push((t.raw(), x, y, image.clone()));
        Ok(())
    }
}

fn image(w: usize, h: usize, c: Color32) -> ImageData {
    ImageData::Color(Arc::new(ColorImage::new([w, h], vec![c; w * h])))
}

fn mesh(tex: egui::TextureId) -> ClippedPrimitive {
    let mut m = Mesh::with_texture(tex);
    for p in [[1.0, 2.0], [11.0, 2.0], [1.0, 12.0]] {
        m.vertices.push(Vertex {
            pos: Pos2::new(p[0], p[1]),
            uv: Pos2::new(0.5, 0.5),
            color: Color32::from_rgba_premultiplied(10, 20, 30, 40),
        });
    }
    m.indices = vec![0, 1, 2];
    ClippedPrimitive {
        clip_rect: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(50.0, 40.0)),
        primitive: Primitive::Mesh(m),
    }
}

#[test]
fn textures_are_kept_updated_and_made_again_after_a_clear() {
    let mut r = Count::default();
    let mut p = Painter::new();
    let id = egui::TextureId::Managed(0);
    let mut d = TexturesDelta::default();
    d.set.push((
        id,
        ImageDelta::full(image(4, 2, Color32::WHITE), TextureOptions::LINEAR),
    ));
    p.set_textures(&mut r, &d).unwrap();
    // created at the first paint, in pixels at 2 pixels per point
    let ms = p.meshes(&mut r, &[mesh(id)], 2.0).unwrap();
    assert_eq!(r.created.len(), 1);
    assert_eq!(ms[0].texture, Some(TextureId::from_raw(0)));
    assert_eq!(ms[0].clip, [0.0, 0.0, 100.0, 80.0]);
    assert_eq!(ms[0].vertices[1].pos, [22.0, 4.0]);
    assert_eq!(ms[0].vertices[0].color, [10, 20, 30, 40]);
    assert!(!ms[0].opaque);
    // a partial update goes to the renderer and the kept copy
    let mut d = TexturesDelta::default();
    d.set.push((
        id,
        ImageDelta::partial([2, 1], image(2, 1, Color32::BLACK), TextureOptions::LINEAR),
    ));
    p.set_textures(&mut r, &d).unwrap();
    assert_eq!(r.updates.len(), 1);
    assert_eq!((r.updates[0].1, r.updates[0].2), (2, 1));
    // after a clear the kept copy (with the update) is created again
    p.invalidate();
    p.meshes(&mut r, &[mesh(id)], 1.0).unwrap();
    assert_eq!(r.created.len(), 2);
    let px = |x: usize, y: usize| r.created[1].rgba[(y * 4 + x) * 4];
    assert_eq!(px(0, 0), 255);
    assert_eq!(px(3, 1), 0);
    // a user texture is the renderer's, drawn opaque; freed textures are forgotten
    let ms = p.meshes(&mut r, &[mesh(egui::TextureId::User(7))], 1.0).unwrap();
    assert_eq!(ms[0].texture, Some(TextureId::from_raw(7)));
    assert!(ms[0].opaque);
    let mut d = TexturesDelta::default();
    d.free.push(id);
    p.free_textures(&d);
    assert_eq!(p.kept(), 0);
}

#[test]
fn an_update_before_creation_is_an_error() {
    let mut r = Count::default();
    let mut p = Painter::new();
    let mut d = TexturesDelta::default();
    d.set.push((
        egui::TextureId::Managed(3),
        ImageDelta::partial([0, 0], image(1, 1, Color32::BLACK), TextureOptions::LINEAR),
    ));
    assert!(p.set_textures(&mut r, &d).is_err());
}
