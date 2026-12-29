use super::*;

#[test]
fn bgra_and_10_bit_rows_become_rgba() {
    // two texels a row, a stride of 12 (4 bytes of padding)
    let data = [1, 2, 3, 0, 4, 5, 6, 9, 0xEE, 0xEE, 0xEE, 0xEE];
    let both = [&data[..], &data[..]].concat();
    let rgba = to_rgba(wgpu::TextureFormat::Bgra8Unorm, &both, 2, 2, 12).unwrap();
    assert_eq!(&rgba[..8], &[3, 2, 1, 255, 6, 5, 4, 255]);
    assert_eq!(&rgba[8..], &rgba[..8]);
    let same = to_rgba(wgpu::TextureFormat::Rgba8UnormSrgb, &data, 2, 1, 12).unwrap();
    assert_eq!(same, [1, 2, 3, 255, 4, 5, 6, 255]);
    // 10-bit: r 1023, g 0, b 512
    let v: u32 = 1023 | (512 << 20) | (3 << 30);
    let ten = to_rgba(wgpu::TextureFormat::Rgb10a2Unorm, &v.to_le_bytes(), 1, 1, 4).unwrap();
    assert_eq!(ten, [255, 0, 128, 255]);
    assert!(to_rgba(wgpu::TextureFormat::Rgba16Float, &[0; 8], 1, 1, 8).is_err());
}

/// A known clear color through the same copy and conversion as a window screenshot, on BGRA surfaces both plain
/// and sRGB (the sRGB one stores, and so shows, the encoded bytes).
#[test]
fn a_cleared_bgra_target_reads_back_as_shown() {
    let opts = crate::wgpu_backend::test_support::check_options();
    let r = match WgpuRenderer::new(&opts) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("no software adapter: {e}; skipped");
            return;
        }
    };
    let (d, q) = r.device_queue();
    let (w, h) = (70u32, 3u32);
    let clear = wgpu::Color {
        r: 0.2,
        g: 0.4,
        b: 0.6,
        a: 1.0,
    };
    for (format, want) in [
        (wgpu::TextureFormat::Bgra8Unorm, [51u8, 102, 153]),
        // the sRGB encodings of 0.2, 0.4, 0.6
        (wgpu::TextureFormat::Bgra8UnormSrgb, [124, 170, 203]),
    ] {
        let tex = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot test"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let mut enc = d.create_command_encoder(&Default::default());
        drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        q.submit([enc.finish()]);
        let (gw, gh, rgba) = r.read_texture(&tex).unwrap();
        assert_eq!((gw, gh), (w, h));
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        for px in rgba.chunks_exact(4) {
            for c in 0..3 {
                assert!(px[c].abs_diff(want[c]) <= 1, "{format:?}: {px:?} want {want:?}");
            }
            assert_eq!(px[3], 255);
        }
    }
}
