//! Mip chains built on the GPU: each level from the one above by the same 2 x 2 box as the CPU chain (`mip_chain`:
//! the colors averaged in linear light through the same table, summed in the same order, written back as the code
//! `linear_to_srgb` gives; the alpha's sum divided by 4, rounded down; the last row and column repeated at an odd
//! size), one render pass a level. The code is found from a table of the least linear value of each code (made
//! from `linear_to_srgb` itself), so no power function runs on the GPU; the test below checks the texels against
//! the CPU chain on the device.

/// The tables the shader reads: `linear` per code, then for each code the least f32 that `linear_to_srgb` turns
/// into that code or more (found by bisection over the f32 bit patterns of 0..1, where the function rises).
fn tables() -> Vec<f32> {
    let lin = crate::mipchain::srgb_to_linear_table();
    let mut out = lin.to_vec();
    out.push(-1.0);
    for c in 1..=255u8 {
        let (mut lo, mut hi) = (0u32, 1.0f32.to_bits());
        // the least bits b in lo..=hi with linear_to_srgb(b) >= c (hi always qualifies: 1.0 gives 255)
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if crate::mipchain::linear_to_srgb(f32::from_bits(mid)) >= c {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        out.push(f32::from_bits(lo));
    }
    out
}

use crate::scene::Image;

const SHADER: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
// lin: 8-bit code -> linear light (the CPU chain's table); bound[c]: the least linear value the CPU chain writes as
// code c or more (bound[0] below every value)
struct Tables {
    lin: array<vec4<f32>, 64>,
    bound: array<vec4<f32>, 64>,
}
@group(0) @binding(1) var<uniform> t: Tables;

fn lin(c: u32) -> f32 {
    return t.lin[c >> 2u][c & 3u];
}

fn bound(c: u32) -> f32 {
    return t.bound[c >> 2u][c & 3u];
}

// the code the CPU chain's linear_to_srgb gives for v: the largest c with bound(c) <= v
fn code(v: f32) -> u32 {
    var lo = 0u;
    var hi = 256u;
    while (hi - lo > 1u) {
        let mid = (lo + hi) / 2u;
        if (bound(mid) <= v) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    return lo;
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(src, 0));
    let at = vec2<i32>(p.xy) * 2;
    var a = 0u;
    var l = vec3<f32>(0.0);
    for (var k = 0; k < 4; k++) {
        let q = min(at + vec2<i32>(k & 1, k >> 1u), size - vec2<i32>(1));
        let c = vec4<u32>(round(textureLoad(src, q, 0) * 255.0));
        l += vec3<f32>(lin(c.r), lin(c.g), lin(c.b));
        a += c.a;
    }
    let m = l * 0.25;
    return vec4<f32>(f32(code(m.r)), f32(code(m.g)), f32(code(m.b)), f32(a / 4u)) / 255.0;
}
"#;

/// The mip pass's pipeline.
pub(super) struct MipGen {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    table: wgpu::Buffer,
}

impl MipGen {
    /// The pass (None: its table could not be written; the CPU chain is used).
    pub(super) fn new(d: &wgpu::Device) -> Option<MipGen> {
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mips"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mips"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let t = tables();
        let table = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mip tables"),
            size: (t.len() * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        {
            let mut m = table.slice(..).get_mapped_range_mut().ok()?;
            m.copy_from_slice(bytemuck::cast_slice(&t));
        }
        table.unmap();
        let pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mips"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mips"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Some(MipGen {
            layout,
            pipeline,
            table,
        })
    }

    /// `image` as a texture with its whole mip chain: the first level written, the rest drawn (submitted here).
    pub(super) fn texture(&self, d: &wgpu::Device, q: &wgpu::Queue, image: &Image) -> wgpu::Texture {
        let n = crate::mipchain::mip_count(image.width, image.height) as u32;
        let tex = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: n,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        q.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: Some(image.height),
            },
            wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
        );
        if n > 1 {
            let level = |k: u32| {
                tex.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("mip level"),
                    base_mip_level: k,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            };
            let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("mips") });
            for k in 1..n {
                let src = level(k - 1);
                let dst = level(k);
                let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mips"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&src),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: self.table.as_entire_binding(),
                        },
                    ],
                });
                let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mips"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &dst,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                p.set_pipeline(&self.pipeline);
                p.set_bind_group(0, &group, &[]);
                p.draw(0..3, 0..1);
            }
            q.submit([enc.finish()]);
        }
        tex
    }
}

#[cfg(test)]
#[path = "wgpu_mips/tests.rs"]
mod tests;
