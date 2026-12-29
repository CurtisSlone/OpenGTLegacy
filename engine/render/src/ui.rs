//! Tool UI meshes: the triangles an immediate-mode GUI hands over (the Showroom's and the
//! CourseRunner's egui panels), drawn over a target or a window. Title-neutral and GUI-neutral: plain triangles in
//! pixels with a texture, a clip rectangle and premultiplied colors; converting a GUI library's output into these is
//! the caller's job (`engine/ui`).
//!
//! Rules: positions in pixels from the top-left corner; texture coordinates 0..1 read with a linear, clamped
//! sampler; the drawn color is `vertex color x texel` (premultiplied alpha), blended `src + dst x (1 - src alpha)`;
//! colors as stored (no sRGB conversion, like every target of this renderer: a GUI's gamma-space colors draw as on
//! a plain framebuffer); pixels outside `clip` are not drawn; meshes in list order, no depth.

use crate::scene::TextureId;

/// A UI vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UiVertex {
    /// Pixels from the target's top-left corner.
    pub pos: [f32; 2],
    /// Texture coordinates, 0..1.
    pub uv: [f32; 2],
    /// RGBA8, premultiplied by alpha.
    pub color: [u8; 4],
}

/// A UI triangle list with one texture and one clip rectangle.
#[derive(Clone, Debug, Default)]
pub struct UiMesh {
    /// Pixels drawn: x0, y0, x1, y1 (clamped to the target; an empty rectangle draws nothing).
    pub clip: [f32; 4],
    /// The texture (None: white).
    pub texture: Option<TextureId>,
    /// The texel's alpha taken as 1 (a 3D picture from [`crate::Renderer::target_texture`], whose alpha is what the
    /// frame wrote).
    pub opaque: bool,
    pub vertices: Vec<UiVertex>,
    /// A triangle list (a multiple of 3, each index under `vertices.len()`).
    pub indices: Vec<u32>,
}

impl UiMesh {
    /// Checks the indices and the counts (an error text naming mesh `k`).
    pub(crate) fn check(&self, k: usize) -> Result<(), String> {
        if !self.indices.len().is_multiple_of(3) {
            return Err(format!(
                "ui mesh {k}: {} indices, not a multiple of 3",
                self.indices.len()
            ));
        }
        let n = self.vertices.len();
        if let Some(i) = self.indices.iter().find(|&&i| i as usize >= n) {
            return Err(format!("ui mesh {k}: index {i} past its {n} vertices"));
        }
        Ok(())
    }

    /// The clip rectangle in whole pixels inside a `w` x `h` target: x, y, width, height (None: empty).
    pub(crate) fn scissor(&self, w: u32, h: u32) -> Option<[u32; 4]> {
        let c = self.clip;
        let x0 = c[0].floor().clamp(0.0, w as f32) as u32;
        let y0 = c[1].floor().clamp(0.0, h as f32) as u32;
        let x1 = c[2].ceil().clamp(0.0, w as f32) as u32;
        let y1 = c[3].ceil().clamp(0.0, h as f32) as u32;
        (x1 > x0 && y1 > y0).then(|| [x0, y0, x1 - x0, y1 - y0])
    }
}

#[cfg(test)]
mod tests;
