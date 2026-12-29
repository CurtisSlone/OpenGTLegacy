use super::*;

/// Level `k` of `tex` (`w` x `h`) read back.
fn read(d: &wgpu::Device, q: &wgpu::Queue, tex: &wgpu::Texture, k: u32, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let buf = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = d.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: k,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    q.submit([enc.finish()]);
    let s = buf.slice(..);
    s.map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let m = s.get_mapped_range().unwrap();
    let mut out = Vec::new();
    for y in 0..h {
        let a = (y * row) as usize;
        out.extend_from_slice(&m[a..a + (w * 4) as usize]);
    }
    out
}

/// The chain one texel at a time, written out (the reference for the row-split chain).
fn serial_chain(image: &Image) -> Vec<Image> {
    let lin = crate::mipchain::srgb_to_linear_table();
    let mut out = vec![image.clone()];
    while (out[out.len() - 1].width, out[out.len() - 1].height) != (1, 1) {
        let p = &out[out.len() - 1];
        let (w, h) = ((p.width / 2).max(1), (p.height / 2).max(1));
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                for ch in 0..4 {
                    let (mut s, mut l) = (0u32, 0.0f32);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (2 * x + dx).min(p.width - 1);
                        let sy = (2 * y + dy).min(p.height - 1);
                        let v = p.rgba[((sy * p.width + sx) * 4 + ch) as usize];
                        s += v as u32;
                        l += lin[v as usize];
                    }
                    rgba[((y * w + x) * 4 + ch) as usize] = if ch == 3 {
                        (s / 4) as u8
                    } else {
                        crate::mipchain::linear_to_srgb(l * 0.25)
                    };
                }
            }
        }
        out.push(Image {
            width: w,
            height: h,
            rgba,
        });
    }
    out
}

#[test]
fn the_row_split_chain_is_the_serial_one() {
    for (w, h) in [(517u32, 300u32), (256, 256), (3, 700), (1, 1)] {
        let rgba: Vec<u8> = (0..w * h * 4)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let img = Image {
            width: w,
            height: h,
            rgba,
        };
        let a = crate::mipchain::mip_chain(&img);
        let b = serial_chain(&img);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!((x.width, x.height), (y.width, y.height));
            assert!(x.rgba == y.rgba, "{w}x{h} level {}x{}", x.width, x.height);
        }
    }
}

#[test]
fn the_bound_table_gives_linear_to_srgbs_code() {
    let t = tables();
    let (lin, bound) = t.split_at(256);
    let code = |v: f32| (0..256).rev().find(|&c| bound[c] <= v).unwrap_or(0) as u8;
    let mut x = 12345u32;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let b = x.to_le_bytes();
        let l = b.iter().fold(0.0f32, |s, &v| s + lin[v as usize]) * 0.25;
        assert_eq!(code(l), crate::mipchain::linear_to_srgb(l), "{b:?}");
    }
    for c in 0..=255u8 {
        let v = lin[c as usize];
        assert_eq!(code(v), crate::mipchain::linear_to_srgb(v));
    }
}

#[test]
fn gpu_mips_are_the_cpu_chain() {
    let r = match crate::WgpuRenderer::new(&crate::GpuOptions {
        adapter: crate::AdapterChoice::Software,
        ..Default::default()
    }) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no software adapter: {e}; skipped");
            return;
        }
    };
    let (d, q) = r.device_queue();
    let g = MipGen::new(d).expect("the mip pass");
    // odd sizes (the last row and column repeated) and a ramp of values (the rounding down)
    for (w, h) in [(37u32, 20u32), (64, 64), (5, 1), (1, 3)] {
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 37 % 251) as u8).collect();
        let img = Image {
            width: w,
            height: h,
            rgba,
        };
        let tex = g.texture(d, q, &img);
        let cpu = crate::mipchain::mip_chain(&img);
        assert_eq!(cpu.len(), crate::mipchain::mip_count(w, h));
        for (k, l) in cpu.iter().enumerate() {
            assert_eq!(
                read(d, q, &tex, k as u32, l.width, l.height),
                l.rgba,
                "{w}x{h} level {k}"
            );
        }
    }
}
