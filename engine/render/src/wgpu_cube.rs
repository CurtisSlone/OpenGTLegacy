//! The live cube ([`crate::probe`]): six square faces drawn by the renderer itself from the frame's own items
//! around a point, the coated items left out,
//! each face drawn into a scratch target and copied into its place in a strip of six faces. A picture draws
//! [`crate::LiveCube::faces`] faces in turn; all six at the first use, when asked (`fresh`), after a jump of more
//! than [`crate::probe::CUBE_CUT`] m or when the last picture drew none.

use super::{DEPTH_FORMAT, OFFSCREEN_FORMAT, WgpuRenderer};
use crate::scene::{DrawItem, Frame, Layer};
use crate::{RenderError, math, probe};

pub(super) struct CubeState {
    pub size: u32,
    strip: wgpu::Texture,
    pub view: wgpu::TextureView,
    /// One scratch target per face, so a picture's faces are copied into the strip together (one submit, one error
    /// scope: each scope pop waits on the device, slow on some drivers).
    scratch: Vec<(wgpu::Texture, wgpu::TextureView)>,
    depth: wgpu::TextureView,
    /// The next face to draw.
    next: u32,
    /// Where the faces were last drawn (None: never).
    last: Option<[f32; 3]>,
    /// Every face has been drawn at least once since the cube was made.
    pub drawn: bool,
    /// The last picture asked for the cube.
    used: bool,
    /// Faces drawn by the last picture (for timing logs).
    pub faces_last: u32,
}

fn texture(
    d: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    usage: wgpu::TextureUsages,
    f: wgpu::TextureFormat,
) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: f,
        usage,
        view_formats: &[],
    })
}

impl CubeState {
    fn new(d: &wgpu::Device, size: u32) -> CubeState {
        use wgpu::TextureUsages as U;
        let strip = texture(
            d,
            "live cube",
            6 * size,
            size,
            U::TEXTURE_BINDING | U::COPY_DST,
            OFFSCREEN_FORMAT,
        );
        let scratch = (0..6)
            .map(|_| {
                let t = texture(
                    d,
                    "live cube face",
                    size,
                    size,
                    U::RENDER_ATTACHMENT | U::COPY_SRC,
                    OFFSCREEN_FORMAT,
                );
                let v = t.create_view(&Default::default());
                (t, v)
            })
            .collect();
        let depth = texture(d, "live cube depth", size, size, U::RENDER_ATTACHMENT, DEPTH_FORMAT);
        CubeState {
            size,
            view: strip.create_view(&Default::default()),
            strip,
            scratch,
            depth: depth.create_view(&Default::default()),
            next: 0,
            last: None,
            drawn: false,
            used: false,
            faces_last: 0,
        }
    }
}

impl WgpuRenderer {
    /// Draws the faces of the live cube `frame` asks for (none: nothing; the cube is then marked unused at High quality, so
    /// the next picture that asks draws every face).
    pub(super) fn update_cube(&mut self, frame: &Frame<'_>) -> Result<(), RenderError> {
        let Some(c) = frame.env.and_then(|e| e.cube) else {
            // (below High a draw without a cube between two pictures, the mirror's, does not cost all six faces)
            let keep = self.quality < crate::Quality::High;
            for st in self.cubes.iter_mut().flatten() {
                st.used &= keep;
                st.faces_last = 0;
            }
            return Ok(());
        };
        let size = c.size.clamp(8, 1024);
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        if 6 * size > max {
            return Err(RenderError::Invalid(format!(
                "live cube: 6 x {size} px past the device's {max}"
            )));
        }
        let slot = usize::from(c.slot);
        if self.cubes.len() <= slot {
            self.cubes.resize_with(slot + 1, || None);
        }
        if self.cubes[slot].as_ref().is_none_or(|s| s.size != size) {
            let st = self.scoped("live cube", |s| CubeState::new(&s.gpu.device, size))?;
            self.cubes[slot] = Some(st);
        }
        let (all, start) = {
            let Some(st) = &self.cubes[slot] else { return Ok(()) };
            let jumped = st.last.is_none_or(|l| {
                let d = math::sub(c.center, l);
                math::dot(d, d) > probe::CUBE_CUT * probe::CUBE_CUT
            });
            (c.fresh || jumped || !st.used || !st.drawn, st.next)
        };
        let count = if all { 6 } else { c.faces.clamp(1, 6) };
        // the faces' items: the frame's, the coated ones (the cars) and the hidden ones left out, the backdrop moved
        // from the eye to the cube's center, the rest within reach of it
        let eye = frame.camera.eye;
        let shift = math::sub(c.center, eye);
        let mut items: Vec<DrawItem> = Vec::with_capacity(frame.items.len());
        // per item: its bounding sphere from the cube's center (None: always drawn, the backdrop)
        let mut spheres: Vec<Option<([f32; 3], f32)>> = Vec::with_capacity(frame.items.len());
        for it in frame.items {
            if it.coat > 0.0 || it.door == 0.0 {
                continue;
            }
            let mut it = *it;
            if it.layer == Layer::Backdrop {
                for (t, d) in it.transform[3].iter_mut().zip(shift) {
                    *t += d;
                }
            } else if c.far > 0.0 {
                let Some(m) = self.meshes.get(it.mesh.0 as usize) else {
                    continue;
                };
                let p = math::mat4_transform_point(&it.transform, m.center);
                let d = math::sub(p, c.center);
                // the bounding sphere in world units (the transform's largest axis scale)
                let t = &it.transform;
                let k = (0..3)
                    .map(|a| t[a][0] * t[a][0] + t[a][1] * t[a][1] + t[a][2] * t[a][2])
                    .fold(0.0f32, f32::max)
                    .sqrt();
                let r = m.radius * k;
                let reach = c.far + r;
                if math::dot(d, d) > reach * reach {
                    continue;
                }
                it.highlight = false;
                items.push(it);
                spheres.push(Some((d, r)));
                continue;
            }
            it.highlight = false;
            items.push(it);
            spheres.push(None);
        }
        // Every material's pipelines for the cube's format too, so a course section first seen in a face
        // does not make its pipelines mid-race
        if self.warmed.get(&OFFSCREEN_FORMAT).copied().unwrap_or(0) < self.materials.len() {
            let scope = self.gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            self.warm_pipelines(OFFSCREEN_FORMAT);
            if let Some(e) = pollster::block_on(scope.pop()) {
                return Err(RenderError::Gpu(format!("live cube pipelines: {e}")));
            }
        }
        let mut drawn = Vec::with_capacity(count as usize);
        for k in 0..count {
            let f = ((start + k) % 6) as usize;
            // the face's items: the spheres not wholly outside its 90 degree frustum
            let shown: Vec<DrawItem> = items
                .iter()
                .zip(&spheres)
                .filter(|(_, s)| s.is_none_or(|(d, r)| probe::face_sees(f, d, r)))
                .map(|(it, _)| *it)
                .collect();
            let face = Frame {
                camera: probe::face_camera(f, c.center),
                light: frame.light,
                exposure: frame.exposure,
                clear: frame.clear,
                items: &shown,
                env: frame.env.map(|e| crate::ReflectionEnv { cube: None, ..e }),
            };
            let (view, depth) = match &self.cubes[slot] {
                Some(st) => (st.scratch[f].1.clone(), st.depth.clone()),
                None => return Ok(()),
            };
            self.draw(&view, &depth, OFFSCREEN_FORMAT, size, size, &face, None)?;
            drawn.push(f);
        }
        if let Some(st) = &self.cubes[slot] {
            self.scoped("live cube copy", |s| {
                let mut enc = s.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("live cube"),
                });
                for &f in &drawn {
                    enc.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &st.scratch[f].0,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: &st.strip,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: f as u32 * size,
                                y: 0,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: size,
                            height: size,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                s.gpu.queue.submit([enc.finish()]);
            })?;
        }
        if let Some(st) = &mut self.cubes[slot] {
            st.next = (start + count) % 6;
            st.last = Some(c.center);
            st.used = true;
            st.faces_last = count;
            if count == 6 {
                st.drawn = true;
            }
        }
        Ok(())
    }
}
