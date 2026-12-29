//! Draws small synthetic scenes offscreen on the software adapter (lavapipe / llvmpipe, WARP) and checks pixels.
//! With no software adapter on the machine the test prints why and passes, unless `GTL_RENDER_REQUIRE=1`. The
//! adapter is the software one on its own API (`GpuOptions::for_checks`) unless `GTL_RENDER_ADAPTER` is set.

use engine_render::{
    AlphaMode, BlendMode, Camera, Cull, DrawItem, Filter, Frame, Image, Layer, Light,
    MaterialDesc, MeshData, Range, RenderError, Renderer, UvSource, Vertex, VertexColorMode, WgpuRenderer, Wrap,
    mat4_identity,
};

mod common;

/// One device at a time in this process. Each lavapipe device starts its llvmpipe and queue threads, and glibc gives
/// each new thread a malloc arena that reserves 128 MB of address space: one device took about 8.3 GB (65 arenas on
/// this 24-core machine), so two test threads with a device each passed `ulimit -v 9000000` and lavapipe / wgpu
/// crashed (SIGSEGV or abort) on a failed mapping instead of returning an error. Held for a test's whole body, so the
/// device is dropped (its threads ended) before the next opens one. `MALLOC_ARENA_MAX=2` also avoids it (one device
/// then fits under 3 GB).
fn one_device() -> std::sync::MutexGuard<'static, ()> {
    static DEVICE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    DEVICE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The software adapter on its own API (`GpuOptions::for_checks`), unless `GTL_RENDER_ADAPTER` names another.
fn software() -> Option<WgpuRenderer> {
    let opts = common::check_options();
    match WgpuRenderer::new(&opts) {
        Ok(r) => Some(r),
        Err(RenderError::NoAdapter(e)) if std::env::var("GTL_RENDER_REQUIRE").as_deref() != Ok("1") => {
            eprintln!("skipped: no software adapter ({e})");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// A square in the plane z = `z`, from (x0, y0) to (x1, y1), uvs 0..1, counter-clockwise seen from +z.
fn quad(x0: f32, y0: f32, x1: f32, y1: f32, z: f32, color: [u8; 4], m: engine_render::MaterialId) -> MeshData {
    let v = |x, y, u, w| Vertex {
        position: [x, y, z],
        normal: [0.0; 3],
        uv: [u, w],
        color,
    };
    MeshData {
        vertices: vec![
            v(x0, y0, 0.0, 1.0),
            v(x1, y0, 1.0, 1.0),
            v(x1, y1, 1.0, 0.0),
            v(x0, y1, 0.0, 0.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![Range {
            first: 0,
            count: 6,
            material: m,
        }],
    }
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn near(a: [u8; 4], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|k| (a[k] as i32 - b[k] as i32).abs() <= tol)
}

#[test]
fn draws_textured_clipped_blended_and_culled_meshes() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let info = r.info();
    eprintln!("adapter: {} ({}, software {})", info.name, info.backend, info.software);
    if std::env::var_os("GTL_RENDER_ADAPTER").is_none() {
        assert!(info.software, "the software adapter was asked for: {info:?}");
    }

    // texture: left half red, right half transparent (alpha 0), so clip drops the right half
    let (tw, th) = (4u32, 4u32);
    let mut rgba = Vec::new();
    for _y in 0..th {
        for x in 0..tw {
            rgba.extend_from_slice(if x < 2 { &[255, 0, 0, 255] } else { &[0, 0, 0, 0] });
        }
    }
    let tex = r
        .create_texture(
            &Image {
                width: tw,
                height: th,
                rgba,
            },
            false,
        )
        .unwrap();
    let unlit = MaterialDesc {
        lit: false,
        ..Default::default()
    };
    let clip = r
        .create_material(&MaterialDesc {
            texture: Some(tex),
            filter: Filter::Nearest,
            wrap: [Wrap::Clamp; 2],
            alpha: AlphaMode::Clip(0.5),
            ..unlit.clone()
        })
        .unwrap();
    // blue, blended half and half over what is behind
    let avg = r
        .create_material(&MaterialDesc {
            alpha: AlphaMode::Blend {
                mode: BlendMode::Average,
                stp: false,
            },
            vertex_color: VertexColorMode::Modulate,
            ..unlit.clone()
        })
        .unwrap();
    // green, culled when its back faces the camera
    let culled = r
        .create_material(&MaterialDesc {
            cull: Cull::BackCcw,
            ..unlit.clone()
        })
        .unwrap();

    let back = r.create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], clip)).unwrap();
    let front = r
        .create_mesh(&quad(0.0, -1.0, 1.0, 0.0, 0.5, [0, 0, 255, 255], avg))
        .unwrap();
    // drawn clockwise as seen from the camera: culled
    let mut g = quad(-1.0, 0.2, -0.2, 1.0, 0.6, [0, 255, 0, 255], culled);
    g.indices = vec![0, 2, 1, 0, 3, 2];
    let hidden = r.create_mesh(&g).unwrap();

    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let items: Vec<DrawItem> = [back, front, hidden]
        .into_iter()
        .map(|mesh| DrawItem::new(mesh, mat4_identity()))
        .collect();
    let frame = Frame {
        camera: Camera {
            eye: [0.0, 0.0, 3.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.9,
            near: 0.1,
            center: [0.0, 0.0],
            x_scale: 1.0,
        },
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    r.render(target, &frame).unwrap();
    let out = r.read_rgba(target).unwrap();
    assert_eq!(out.len(), (w * h * 4) as usize);

    // the back quad spans about the middle 70% of the picture; its left half is red (texels kept)
    assert!(near(px(&out, w, 20, 20), [255, 0, 0], 2), "{:?}", px(&out, w, 20, 20));
    // its right top quarter: clipped away, the background shows
    assert!(near(px(&out, w, 44, 20), [0, 0, 0], 2), "{:?}", px(&out, w, 44, 20));
    // the front quad (lower right) averaged with the black background: half blue
    let p = px(&out, w, 44, 44);
    assert!(near(p, [0, 0, 128], 3), "{p:?}");
    // the culled quad (upper left) leaves the red visible
    assert!(near(px(&out, w, 24, 24), [255, 0, 0], 2), "{:?}", px(&out, w, 24, 24));
    // the corners are background
    assert!(near(px(&out, w, 1, 1), [0, 0, 0], 0));
    // rows are top to bottom: the red half is on the left, as drawn (not mirrored)
    assert!(near(px(&out, w, 20, 44), [255, 0, 0], 2));
}

#[test]
fn bad_input_is_an_error() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    assert!(
        r.create_texture(
            &Image {
                width: 2,
                height: 2,
                rgba: vec![0; 3]
            },
            false
        )
        .is_err()
    );
    let m = r.create_material(&MaterialDesc::default()).unwrap();
    let mut q = quad(0.0, 0.0, 1.0, 1.0, 0.0, [255; 4], m);
    q.indices.push(99);
    assert!(r.create_mesh(&q).is_err());
    assert!(r.create_target(0, 4).is_err());
}

#[test]
fn a_mirroring_item_keeps_its_front_faces() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let culled = r
        .create_material(&MaterialDesc {
            cull: Cull::BackCcw,
            lit: false,
            ..Default::default()
        })
        .unwrap();
    // counter-clockwise from the camera (its front), on the right; clockwise (its back), on the left
    let front = r
        .create_mesh(&quad(0.2, -0.4, 1.0, 0.4, 0.0, [0, 255, 0, 255], culled))
        .unwrap();
    let mut b = quad(-1.0, -0.4, -0.2, 0.4, 0.0, [255, 0, 0, 255], culled);
    b.indices = vec![0, 2, 1, 0, 3, 2];
    let back = r.create_mesh(&b).unwrap();
    // x mirrored: the front quad lands on the left, the back one on the right
    let mut mirror = mat4_identity();
    mirror[0][0] = -1.0;
    assert!(engine_render::mat4_mirrors(&mirror) && !engine_render::mat4_mirrors(&mat4_identity()));
    let items: Vec<DrawItem> = [front, back]
        .into_iter()
        .map(|mesh| DrawItem::new(mesh, mirror))
        .collect();
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let frame = Frame {
        camera: Camera {
            eye: [0.0, 0.0, 3.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.9,
            near: 0.1,
            center: [0.0, 0.0],
            x_scale: 1.0,
        },
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    r.render(target, &frame).unwrap();
    let out = r.read_rgba(target).unwrap();
    // the front quad, mirrored to the left, is drawn; the back quad, mirrored to the right, stays culled
    assert!(near(px(&out, w, 18, 32), [0, 255, 0], 2), "{:?}", px(&out, w, 18, 32));
    assert!(near(px(&out, w, 46, 32), [0, 0, 0], 0), "{:?}", px(&out, w, 46, 32));
}

fn front_camera() -> Camera {
    Camera {
        eye: [0.0, 0.0, 3.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.9,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    }
}

/// The backdrop (sky domes) draws first and the scene over it, whatever order the materials, meshes and items were
/// created or listed in. The backdrop quad here is nearer the camera than the scene and writes depth, as a small sky
/// dome around the eye would: drawn by material creation order (the scene's material first) it would cover the
/// scene, and without the depth clear after it the scene would fail the depth test.
#[test]
fn the_backdrop_draws_first_whatever_the_creation_order() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = MaterialDesc {
        lit: false,
        ..Default::default()
    };
    // the scene's material is created first, the backdrop's second
    let scene_mat = r.create_material(&unlit.clone()).unwrap();
    let sky_mat = r.create_material(&unlit).unwrap();
    let sky_blend = r
        .create_material(&MaterialDesc {
            alpha: AlphaMode::Blend {
                mode: BlendMode::Average,
                stp: false,
            },
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let scene = r
        .create_mesh(&quad(-0.5, -0.5, 0.5, 0.5, 0.0, [255, 0, 0, 255], scene_mat))
        .unwrap();
    // the sky: an opaque blue wall in front of the scene, then a green sheet averaged over it (listed in this order)
    let sky = r
        .create_mesh(&quad(-4.0, -4.0, 4.0, 4.0, 1.0, [0, 0, 255, 255], sky_mat))
        .unwrap();
    let cloud = r
        .create_mesh(&quad(-4.0, 0.2, 4.0, 4.0, 1.5, [0, 255, 0, 255], sky_blend))
        .unwrap();
    let item = |mesh, layer| DrawItem {
        layer,
        ..DrawItem::new(mesh, mat4_identity())
    };
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    for items in [
        [
            item(scene, Layer::Scene),
            item(sky, Layer::Backdrop),
            item(cloud, Layer::Backdrop),
        ],
        [
            item(sky, Layer::Backdrop),
            item(cloud, Layer::Backdrop),
            item(scene, Layer::Scene),
        ],
    ] {
        let frame = Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: None,
        };
        r.render(target, &frame).unwrap();
        let out = r.read_rgba(target).unwrap();
        // the scene in the middle, over the backdrop
        assert!(near(px(&out, w, 32, 32), [255, 0, 0], 2), "{:?}", px(&out, w, 32, 32));
        // the backdrop around it, below the cloud: blue
        assert!(near(px(&out, w, 4, 60), [0, 0, 255], 2), "{:?}", px(&out, w, 4, 60));
        // the cloud averaged over the blue, in the backdrop's own order (after the blue)
        assert!(near(px(&out, w, 4, 4), [0, 128, 128], 3), "{:?}", px(&out, w, 4, 4));
    }
}

/// The exposure multiplies every drawn color, lit or not; a light divided by it comes out as before.
#[test]
fn the_exposure_scales_the_frame() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = r
        .create_material(&MaterialDesc {
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let lit = r.create_material(&MaterialDesc::default()).unwrap();
    let left = r
        .create_mesh(&quad(-1.0, -0.5, -0.1, 0.5, 0.0, [100, 60, 20, 255], unlit))
        .unwrap();
    let right = r
        .create_mesh(&quad(0.1, -0.5, 1.0, 0.5, 0.0, [200, 200, 200, 255], lit))
        .unwrap();
    let items = [left, right].map(|mesh| DrawItem::new(mesh, mat4_identity()));
    let light = Light {
        toward: [0.0, 0.0, 1.0],
        color: [0.25, 0.25, 0.25],
        ambient: [0.25, 0.25, 0.25],
        ..Light::default()
    };
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let mut shot = |exposure: f32, light: Light| {
        let frame = Frame {
            camera: front_camera(),
            light,
            exposure,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: None,
        };
        r.render(target, &frame).unwrap();
        let out = r.read_rgba(target).unwrap();
        (px(&out, w, 16, 32), px(&out, w, 48, 32), px(&out, w, 1, 1))
    };
    let (u1, l1, c1) = shot(1.0, light);
    let half = Light {
        color: [0.125; 3],
        ambient: [0.125; 3],
        ..light
    };
    let (u2, l2, c2) = shot(2.0, half);
    assert!(near(u1, [100, 60, 20], 2), "{u1:?}");
    assert!(near(u2, [200, 120, 40], 2), "{u2:?}");
    // lit: 200 x (0.25 + 0.25) = 100 either way
    assert!(near(l1, [100, 100, 100], 2), "{l1:?}");
    assert!(near(l2, [100, 100, 100], 2), "{l2:?}");
    // the clear color is not scaled
    assert_eq!((c1, c2), ([0, 0, 0, 255], [0, 0, 0, 255]));
}

/// A 4 x 4 texture: the middle 2 x 2 texels `inner`, the ring around them `outer`.
fn ringed(inner: [u8; 4], outer: [u8; 4]) -> Image {
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let mid = (1..3).contains(&x) && (1..3).contains(&y);
            rgba.extend_from_slice(if mid { &inner } else { &outer });
        }
    }
    Image {
        width: 4,
        height: 4,
        rgba,
    }
}

/// A sphere-mapped material takes its coordinates from the normal in the camera's frame: a face toward the camera
/// samples the map's middle, a face turned to the right samples toward its right edge. An item's material override
/// draws its mesh with another material.
#[test]
fn sphere_maps_follow_the_view_normal_and_items_can_override_the_material() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let map = r
        .create_texture(&ringed([0, 255, 0, 255], [255, 0, 0, 255]), false)
        .unwrap();
    let sphere = r
        .create_material(&MaterialDesc {
            texture: Some(map),
            filter: Filter::Nearest,
            wrap: [Wrap::Clamp; 2],
            uv: UvSource::SphereMap,
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let blue = r
        .create_material(&MaterialDesc {
            base_color: [0.0, 0.0, 1.0, 1.0],
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let with_normal = |mut q: MeshData, n: [f32; 3]| {
        for v in &mut q.vertices {
            v.normal = n;
        }
        q
    };
    // left: facing the camera (the map's middle, green); right: turned 37 degrees to the right (u = 0.8, red)
    let facing = r
        .create_mesh(&with_normal(
            quad(-1.0, -0.5, -0.1, 0.5, 0.0, [255; 4], sphere),
            [0.0, 0.0, 1.0],
        ))
        .unwrap();
    let turned = r
        .create_mesh(&with_normal(
            quad(0.1, -0.5, 1.0, 0.5, 0.0, [255; 4], sphere),
            [0.6, 0.0, 0.8],
        ))
        .unwrap();
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let mut shot = |items: &[DrawItem]| {
        let frame = Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items,
            env: None,
        };
        r.render(target, &frame).unwrap();
        let out = r.read_rgba(target).unwrap();
        (px(&out, w, 16, 32), px(&out, w, 48, 32))
    };
    let (a, b) = shot(&[
        DrawItem::new(facing, mat4_identity()),
        DrawItem::new(turned, mat4_identity()),
    ]);
    assert!(near(a, [0, 255, 0], 2), "{a:?}");
    assert!(near(b, [255, 0, 0], 2), "{b:?}");
    // the same meshes, the left one drawn with another material
    let (a, b) = shot(&[
        DrawItem {
            material: Some(blue),
            ..DrawItem::new(facing, mat4_identity())
        },
        DrawItem::new(turned, mat4_identity()),
    ]);
    assert!(near(a, [0, 0, 255], 2), "{a:?}");
    assert!(near(b, [255, 0, 0], 2), "{b:?}");
}

/// An item's light row moves the masked texels of a masked material toward its color by its factor (and leaves
/// the unmasked ones); a material without a mask ignores it. A lit material with its own terms is lit as
/// `emission + ambient x La + diffuse x Ld x max(N . L, 0)`.
#[test]
fn light_rows_move_masked_texels_and_materials_can_have_their_own_lit_terms() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    // the mask: the middle 2 x 2 texels unmasked (0), the ring masked (1)
    let mask = r
        .create_texture(&ringed([0, 0, 0, 255], [255, 255, 255, 255]), false)
        .unwrap();
    let white = MaterialDesc {
        filter: Filter::Nearest,
        wrap: [Wrap::Clamp; 2],
        lit: false,
        ..Default::default()
    };
    let masked = r
        .create_material(&MaterialDesc {
            light_mask: Some(mask),
            ..white.clone()
        })
        .unwrap();
    let plain = r.create_material(&white).unwrap();
    // one quad filling most of the picture: uv 0..1 across it
    let big = r
        .create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], masked))
        .unwrap();
    let small = r
        .create_mesh(&quad(-0.2, -0.2, 0.2, 0.2, 0.5, [255; 4], plain))
        .unwrap();
    let row = engine_render::LightRow {
        color: [0.0, 0.0, 1.0],
        factor: 0.5,
    };
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let items = [
        DrawItem {
            light_row: Some(row),
            ..DrawItem::new(big, mat4_identity())
        },
        DrawItem {
            light_row: Some(row),
            ..DrawItem::new(small, mat4_identity())
        },
    ];
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    r.render(target, &frame).unwrap();
    let out = r.read_rgba(target).unwrap();
    // the ring (masked): halfway to blue; the middle around the small quad (unmasked): white; the small quad (no
    // mask): white
    let ring = px(&out, w, 14, 14);
    assert!(near(ring, [128, 128, 255], 2), "{ring:?}");
    let mid = px(&out, w, 25, 25);
    assert!(near(mid, [255, 255, 255], 2), "{mid:?}");
    let own = px(&out, w, 32, 32);
    assert!(near(own, [255, 255, 255], 2), "{own:?}");

    // own lit terms: the light from behind (no diffuse), so emission + ambient x La
    let shaded = r
        .create_material(&MaterialDesc {
            shading: Some(engine_render::Shading::plain(
                [1.0, 0.5, 0.0],
                [1.0; 3],
                [0.0, 0.0, 0.25],
            )),
            ..Default::default()
        })
        .unwrap();
    let lit_quad = r
        .create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], shaded))
        .unwrap();
    let items = [DrawItem::new(lit_quad, mat4_identity())];
    let frame = Frame {
        light: Light {
            toward: [0.0, 0.0, -1.0],
            color: [1.0; 3],
            ambient: [0.5; 3],
            ..Light::default()
        },
        items: &items,
        ..frame
    };
    r.render(target, &frame).unwrap();
    let out = r.read_rgba(target).unwrap();
    let p = px(&out, w, 32, 32);
    assert!(near(p, [128, 64, 64], 2), "{p:?}");
}

/// The car model draws what `engine_render::lightmodel` computes: every light with its specular, the
/// clamp and the floor, a baked vertex color left as it is, off the frame's exposure; the reflection model's knee
/// keeps bright paint under its ceiling.
#[test]
fn the_car_model_draws_the_light_model_math() {
    use engine_render::{DirLight, Shading, lightmodel};
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let terms = Shading::specular_terms([0.6, 0.5, 0.4], [0.9, 0.7, 0.5], [0.8; 3], [0.05, 0.0, 0.0], 8.0);
    let mats = [terms, Shading::specular()].map(|s| {
        r.create_material(&MaterialDesc {
            shading: Some(s),
            ..Default::default()
        })
        .unwrap()
    });
    // left half white vertices, right half baked (0.5)
    let mk = |r: &mut WgpuRenderer, m, c: u8| {
        let left = r.create_mesh(&quad(-1.0, -1.0, 0.0, 1.0, 0.0, [255; 4], m)).unwrap();
        let right = r
            .create_mesh(&quad(0.0, -1.0, 1.0, 1.0, 0.0, [c, c, c, 255], m))
            .unwrap();
        [left, right]
    };
    let shown = |s: &Shading, l: &Light, e: f32, white: bool| -> [u8; 3] {
        let sum = lightmodel::specular_sum(s, l, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], e);
        let v = if white { [1.0; 3] } else { [128.0 / 255.0; 3] };
        let k = lightmodel::specular_factor(sum, v, e);
        std::array::from_fn(|i| {
            let base = if white { 1.0 } else { 128.0 / 255.0 };
            ((base * k[i] * e).min(1.0) * 255.0).round() as u8
        })
    };
    // stored lights (GT4-like), drawn at exposure 2 with the light divided by it
    let mut stored = Light::new([0.3, 0.2, 0.93], [0.3, 0.3, 0.3], [0.1, 0.12, 0.14]);
    stored.specular = [0.9; 3];
    stored.more[0] = Some(DirLight {
        toward: [-0.5, 0.0, 0.87],
        color: [0.25; 3],
        specular: [0.5; 3],
    });
    stored.floor = 0.3;
    for (s, m) in [terms, Shading::specular()].iter().zip(mats) {
        let [a, b] = mk(&mut r, m, 128);
        let items = [DrawItem::new(a, mat4_identity()), DrawItem::new(b, mat4_identity())];
        for e in [1.0f32, 2.0] {
            let l = stored.scaled(1.0 / e);
            let frame = Frame {
                camera: front_camera(),
                light: l,
                exposure: e,
                clear: [0.0, 0.0, 0.0, 1.0],
                items: &items,
                env: None,
            };
            r.render(target, &frame).unwrap();
            let out = r.read_rgba(target).unwrap();
            let (pw, pb) = (px(&out, w, 16, 32), px(&out, w, 48, 32));
            let (ww, wb) = (shown(s, &l, e, true), shown(s, &l, e, false));
            assert!(near(pw, ww, 2), "{s:?} x{e}: white {pw:?} against {ww:?}");
            assert!(near(pb, wb, 2), "{s:?} x{e}: baked {pb:?} against {wb:?}");
            // the baked vertex color as stored, whatever the light and exposure
            assert!(near(pb, [128, 128, 128], 2), "{pb:?}");
        }
    }
    let _ = h;
}

/// The 2D overlay's PS1 rules: exact texel blocks at an integer scale, texel 0 transparent, color x texel / 128,
/// semi-transparency only on STP texels, Gouraud colors, list order.
#[test]
fn the_overlay_follows_the_ps1_2d_rules() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (w, h) = (64u32, 32u32);
    let target = r.create_target(w, h).unwrap();
    // a gray background through an empty frame
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [0.25, 0.25, 0.25, 1.0],
        items: &[],
        env: None,
    };
    r.render(target, &frame).unwrap();
    // texels: transparent, opaque red, STP green (half alpha), opaque white
    let tex = r
        .create_texture(
            &Image {
                width: 4,
                height: 1,
                rgba: vec![0, 0, 0, 0, 200, 0, 0, 255, 0, 200, 0, 128, 255, 255, 255, 255],
            },
            false,
        )
        .unwrap();
    let quads = [
        // the whole strip at (0, 0), neutral color, opaque: the STP texel drawn opaque too
        engine_render::Quad2d::sprite(tex, (0.0, 0.0), (0.0, 0.0, 4.0, 1.0), [128; 3]),
        // the strip at (0, 2) half bright, additive semi-transparency
        engine_render::Quad2d::sprite(tex, (0.0, 2.0), (0.0, 0.0, 4.0, 1.0), [64; 3]).blended(BlendMode::Add),
        // a Gouraud quad at (8, 0)..(12, 4): red on the left, blue on the right
        engine_render::Quad2d::shaded(
            [[8.0, 0.0], [12.0, 0.0], [8.0, 4.0], [12.0, 4.0]],
            [[255, 0, 0], [0, 0, 255], [255, 0, 0], [0, 0, 255]],
        ),
        // a flat white quad over the Gouraud's right half: list order
        engine_render::Quad2d::shaded([[10.0, 0.0], [12.0, 0.0], [10.0, 2.0], [12.0, 2.0]], [[255; 3]; 4]),
    ];
    let ov = engine_render::Overlay {
        scale: 4,
        origin: [0, 0],
        quads: &quads,
    };
    r.render_overlay(target, &ov).unwrap();
    let out = r.read_rgba(target).unwrap();
    let bg = [64, 64, 64];
    // row 0: each texel a 4 x 4 block, texel 0 not drawn
    for y in 0..4 {
        for x in 0..4 {
            assert!(near(px(&out, w, x, y), bg, 1), "texel 0 at {x},{y}");
            assert!(near(px(&out, w, 4 + x, y), [200, 0, 0], 1), "red at {x},{y}");
            assert!(
                near(px(&out, w, 8 + x, y), [0, 200, 0], 1),
                "STP drawn opaque at {x},{y}"
            );
            assert!(near(px(&out, w, 12 + x, y), [255, 255, 255], 1), "white at {x},{y}");
        }
    }
    assert!(near(px(&out, w, 2, 5), bg, 1), "nothing between the rows");
    // row 2 (pixels 8..11): color 64 halves the texels; only the STP texel adds to the background
    assert!(near(px(&out, w, 1, 9), bg, 1));
    assert!(near(px(&out, w, 5, 9), [100, 0, 0], 2), "{:?}", px(&out, w, 5, 9));
    assert!(near(px(&out, w, 9, 9), [64, 164, 64], 2), "{:?}", px(&out, w, 9, 9));
    assert!(near(px(&out, w, 13, 9), [128, 128, 128], 2), "{:?}", px(&out, w, 13, 9));
    // Gouraud: left edge red, toward blue; the flat quad over its top right
    let l = px(&out, w, 32, 12);
    assert!(l[0] > 200 && l[2] < 60, "{l:?}");
    let m = px(&out, w, 39, 12);
    assert!(m[0] > 100 && m[2] > 100, "{m:?}");
    assert!(near(px(&out, w, 45, 2), [255, 255, 255], 0));
    assert!(px(&out, w, 45, 12)[2] > 150, "below the flat quad, still the Gouraud");
}

/// Smooth overlay quads (textured, `BlendMode::Alpha`): blended by the texel's alpha, read with bilinear filtering.
#[test]
fn smooth_overlay_quads_blend_by_alpha_and_filter() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (w, h) = (16u32, 8u32);
    let target = r.create_target(w, h).unwrap();
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &[],
        env: None,
    };
    r.render(target, &frame).unwrap();
    // white texels at full, half and no alpha; then black and white opaque
    let a = r
        .create_texture(
            &Image {
                width: 3,
                height: 1,
                rgba: vec![255, 255, 255, 255, 255, 255, 255, 128, 255, 255, 255, 0],
            },
            false,
        )
        .unwrap();
    let b = r
        .create_texture(
            &Image {
                width: 2,
                height: 1,
                rgba: vec![0, 0, 0, 255, 255, 255, 255, 255],
            },
            false,
        )
        .unwrap();
    let quads = [
        // one texel a pixel at (0, 0), drawn in color (200, 100, 0)
        engine_render::Quad2d::sprite(a, (0.0, 0.0), (0.0, 0.0, 3.0, 1.0), [100, 50, 0]).smooth(),
        // the black-white pair stretched over 8 pixels at row 4: a ramp
        engine_render::Quad2d::sprite(b, (0.0, 4.0), (0.0, 0.0, 2.0, 1.0), [128; 3]).smooth(),
    ];
    let quads = [
        quads[0],
        engine_render::Quad2d {
            pts: [[0.0, 4.0], [8.0, 4.0], [0.0, 5.0], [8.0, 5.0]],
            ..quads[1]
        },
        // crisp: the same pair over 8 pixels at row 6 stays two hard halves; the half-alpha texel at (8, 6) blends
        engine_render::Quad2d {
            pts: [[0.0, 6.0], [8.0, 6.0], [0.0, 7.0], [8.0, 7.0]],
            ..quads[1]
        }
        .crisp(),
        engine_render::Quad2d::sprite(a, (7.0, 6.0), (0.0, 0.0, 3.0, 1.0), [128; 3]).crisp(),
    ];
    let ov = engine_render::Overlay {
        scale: 1,
        origin: [0, 0],
        quads: &quads,
    };
    r.render_overlay(target, &ov).unwrap();
    let out = r.read_rgba(target).unwrap();
    assert!(near(px(&out, w, 0, 0), [200, 100, 0], 2), "{:?}", px(&out, w, 0, 0));
    assert!(near(px(&out, w, 1, 0), [100, 50, 0], 3), "{:?}", px(&out, w, 1, 0));
    assert!(near(px(&out, w, 2, 0), [0, 0, 0], 0), "{:?}", px(&out, w, 2, 0));
    // the ramp: dark on the left, light on the right, gray between
    let (l, m, rr) = (px(&out, w, 0, 4)[0], px(&out, w, 4, 4)[0], px(&out, w, 7, 4)[0]);
    assert!(l < 10 && rr > 245 && (100..160).contains(&m), "{l} {m} {rr}");
    let row = |x| px(&out, w, x, 6)[0];
    assert!(row(0) < 5 && row(3) < 5 && row(4) > 250 && row(6) > 250, "crisp halves");
    assert!(near(px(&out, w, 8, 6), [128, 128, 128], 3), "{:?}", px(&out, w, 8, 6));
    assert!(near(px(&out, w, 9, 6), [0, 0, 0], 0), "crisp alpha 0 not drawn");
}

/// A target resized many times keeps one texture, and the ID reads
/// the new picture.
#[test]
fn a_resized_target_keeps_one_texture() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let view = r.create_target(4, 2).unwrap();
    let big = r.create_target(16, 8).unwrap();
    let cleared = |c: [f32; 4]| Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: c,
        items: &[],
        env: None,
    };
    let tex = r.target_texture(view).unwrap();
    let held = r.resource_mark();
    for (k, c) in [(1, [1.0, 0.0, 0.0, 1.0]), (2, [0.0, 1.0, 0.0, 1.0]), (3, [0.0, 0.0, 1.0, 1.0])] {
        r.resize_target(view, 4 * k, 2 * k).unwrap();
        assert_eq!(r.target_texture(view).unwrap(), tex);
        r.render(view, &cleared(c)).unwrap();
        r.render(big, &cleared([0.0, 0.0, 0.0, 1.0])).unwrap();
        let quads = [engine_render::Quad2d::sprite(tex, (0.0, 0.0), (0.0, 0.0, 4.0, 2.0), [128; 3])];
        let ov = engine_render::Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &quads,
        };
        r.render_overlay(big, &ov).unwrap();
        let want = [c[0], c[1], c[2]].map(|v| (v * 255.0) as u8);
        assert!(near(px(&r.read_rgba(big).unwrap(), 16, 1, 1), want, 1), "size {k}");
    }
    assert_eq!(r.resource_mark(), held);
    // gone with a clear to a mark before it: taken anew
    r.clear_resources();
    assert!(r.target_texture(view).is_ok());
    assert_eq!(r.resource_mark().textures, 1);
}

/// A target read as a texture (`target_texture`): a frame rendered offscreen and drawn into another target's overlay
/// with no read back, and live: rendering the first target again changes what the next overlay draw shows.
#[test]
fn a_target_draws_as_an_overlay_texture() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let small = r.create_target(4, 2).unwrap();
    let big = r.create_target(16, 8).unwrap();
    let cleared = |c: [f32; 4]| Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: c,
        items: &[],
        env: None,
    };
    let tex = r.target_texture(small).unwrap();
    // the small target at pixel (2, 2), each texel a 2 x 2 block, over a black big target
    let quads = [engine_render::Quad2d::sprite(
        tex,
        (1.0, 0.0),
        (0.0, 0.0, 4.0, 2.0),
        [128; 3],
    )];
    let ov = engine_render::Overlay {
        scale: 2,
        origin: [0, 2],
        quads: &quads,
    };
    for (c, want) in [([1.0, 0.0, 0.0, 1.0], [255, 0, 0]), ([0.0, 0.0, 1.0, 1.0], [0, 0, 255])] {
        r.render(small, &cleared(c)).unwrap();
        r.render(big, &cleared([0.0, 0.0, 0.0, 1.0])).unwrap();
        r.render_overlay(big, &ov).unwrap();
        let out = r.read_rgba(big).unwrap();
        for (x, y) in [(2, 2), (9, 5), (2, 5), (9, 2)] {
            assert!(
                near(px(&out, 16, x, y), want, 1),
                "{want:?} at {x},{y}: {:?}",
                px(&out, 16, x, y)
            );
        }
        assert!(near(px(&out, 16, 1, 3), [0, 0, 0], 0), "left of the sprite");
        assert!(near(px(&out, 16, 10, 3), [0, 0, 0], 0), "right of the sprite");
        assert!(near(px(&out, 16, 4, 1), [0, 0, 0], 0), "above the sprite");
    }
    // a target that does not exist is an error, not a panic
    assert!(r.target_texture(engine_render::TargetId::from_raw(99)).is_err());
}

#[test]
fn ui_meshes_blend_premultiplied_clip_and_read_targets_opaque() {
    use engine_render::{UiMesh, UiVertex};
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (w, h) = (16u32, 8u32);
    let t = r.create_target(w, h).unwrap();
    let cleared = |c: [f32; 4]| Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: c,
        items: &[],
        env: None,
    };
    // a pixel-aligned rectangle (two triangles)
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]| {
        let v = |x, y, u, v| UiVertex {
            pos: [x, y],
            uv: [u, v],
            color,
        };
        (
            vec![
                v(x0, y0, 0.0, 0.0),
                v(x1, y0, 1.0, 0.0),
                v(x1, y1, 1.0, 1.0),
                v(x0, y1, 0.0, 1.0),
            ],
            vec![0u32, 1, 2, 0, 2, 3],
        )
    };
    // a white texture 2 x 1: opaque white, and transparent (premultiplied: 0)
    let tex = r
        .create_texture(
            &Image {
                width: 2,
                height: 1,
                rgba: vec![255, 255, 255, 255, 0, 0, 0, 0],
            },
            false,
        )
        .unwrap();
    // half-transparent red (premultiplied 128, 0, 0, 128) untextured over the left half, clipped at x = 6
    let (v1, i1) = rect(0.0, 0.0, 8.0, 8.0, [128, 0, 0, 128]);
    // green through the texture's opaque texel over the right half
    let (v2, i2) = rect(8.0, 0.0, 16.0, 8.0, [0, 255, 0, 255]);
    let meshes = [
        UiMesh {
            clip: [0.0, 0.0, 6.0, 8.0],
            texture: None,
            opaque: false,
            vertices: v1,
            indices: i1,
        },
        UiMesh {
            clip: [0.0, 0.0, 16.0, 8.0],
            texture: Some(tex),
            opaque: false,
            vertices: v2.iter().map(|v| UiVertex { uv: [0.25, 0.5], ..*v }).collect(),
            indices: i2,
        },
    ];
    r.render(t, &cleared([0.0, 0.0, 1.0, 1.0])).unwrap();
    r.render_ui(t, &meshes).unwrap();
    let out = r.read_rgba(t).unwrap();
    // red over blue at half: (128, 0, 127)
    assert!(near(px(&out, w, 2, 4), [128, 0, 127], 2), "{:?}", px(&out, w, 2, 4));
    // clipped: blue stays
    assert!(near(px(&out, w, 7, 4), [0, 0, 255], 0), "{:?}", px(&out, w, 7, 4));
    assert!(near(px(&out, w, 12, 4), [0, 255, 0], 2), "{:?}", px(&out, w, 12, 4));
    // a partial texture write turns the opaque texel transparent: the right half shows blue again
    r.update_texture(
        tex,
        0,
        0,
        &Image {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        },
    )
    .unwrap();
    let meshes2 = [UiMesh {
        clip: [0.0, 0.0, 16.0, 8.0],
        texture: Some(tex),
        opaque: false,
        vertices: meshes[1]
            .vertices
            .iter()
            .map(|v| UiVertex { uv: [0.0, 0.5], ..*v })
            .collect(),
        indices: meshes[1].indices.clone(),
    }];
    r.render(t, &cleared([0.0, 0.0, 1.0, 1.0])).unwrap();
    r.render_ui(t, &meshes2).unwrap();
    let out = r.read_rgba(t).unwrap();
    assert!(near(px(&out, w, 12, 4), [0, 0, 255], 2), "{:?}", px(&out, w, 12, 4));
    // another target's picture drawn opaque, even where its alpha is 0 (cleared with alpha 0)
    let pic = r.create_target(4, 4).unwrap();
    r.render(pic, &cleared([1.0, 1.0, 0.0, 0.0])).unwrap();
    let pt = r.target_texture(pic).unwrap();
    let (v3, i3) = rect(0.0, 0.0, 16.0, 8.0, [255; 4]);
    let meshes3 = [UiMesh {
        clip: [0.0, 0.0, 16.0, 8.0],
        texture: Some(pt),
        opaque: true,
        vertices: v3,
        indices: i3,
    }];
    r.render(t, &cleared([0.0, 0.0, 1.0, 1.0])).unwrap();
    r.render_ui(t, &meshes3).unwrap();
    let out = r.read_rgba(t).unwrap();
    assert!(near(px(&out, w, 5, 5), [255, 255, 0], 1), "{:?}", px(&out, w, 5, 5));
    // a target's texture cannot be written; bad meshes and sizes are errors
    let one = Image {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    assert!(r.update_texture(pt, 0, 0, &one).is_err());
    assert!(r.update_texture(tex, 2, 0, &one).is_err());
    let bad = [UiMesh {
        vertices: vec![UiVertex::default(); 2],
        indices: vec![0, 1, 2],
        clip: [0.0, 0.0, 4.0, 4.0],
        ..UiMesh::default()
    }];
    assert!(r.render_ui(t, &bad).is_err());
    // a resized target keeps its id and draws at its new size
    r.resize_target(pic, 8, 2).unwrap();
    r.render(pic, &cleared([0.0, 1.0, 0.0, 1.0])).unwrap();
    assert_eq!(r.read_rgba(pic).unwrap().len(), 8 * 2 * 4);
    assert!(r.resize_target(engine_render::TargetId::from_raw(99), 4, 4).is_err());
}

/// A lent renderer: resources made before a mark stay usable after `clear_resources_to`, those made after it go.
#[test]
fn clearing_back_to_a_mark_keeps_what_came_before() {
    use engine_render::{ResourceMark, UiMesh, UiVertex};
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let t = r.create_target(4, 4).unwrap();
    let img = |c: u8| Image {
        width: 1,
        height: 1,
        rgba: vec![c, c, c, 255],
    };
    let kept = r.create_texture(&img(255), false).unwrap();
    let mark = r.resource_mark();
    assert_eq!(
        mark,
        ResourceMark {
            textures: 1,
            materials: 0,
            meshes: 0
        }
    );
    let gone = r.create_texture(&img(10), false).unwrap();
    let mat = r
        .create_material(&MaterialDesc {
            texture: Some(gone),
            ..MaterialDesc::default()
        })
        .unwrap();
    r.create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], mat)).unwrap();
    assert_eq!(r.resource_mark().textures, 2);
    r.clear_resources_to(mark).unwrap();
    assert_eq!(r.resource_mark(), mark);
    let mesh = |tex| UiMesh {
        clip: [0.0, 0.0, 4.0, 4.0],
        texture: Some(tex),
        opaque: false,
        vertices: [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .iter()
            .map(|&pos| UiVertex {
                pos,
                uv: [0.5, 0.5],
                color: [255; 4],
            })
            .collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    // the kept texture still draws; the dropped one is an error
    r.render_ui(t, &[mesh(kept)]).unwrap();
    let px = r.read_rgba(t).unwrap();
    assert_eq!(&px[..3], &[255, 255, 255]);
    assert!(r.render_ui(t, &[mesh(gone)]).is_err());
    // an empty mark is a full clear
    r.clear_resources_to(ResourceMark::default()).unwrap();
    assert!(r.resource_mark().is_empty());
}

/// No mesh pass writes the target's alpha: an opaque face whose texels carry a low alpha (GT3 stores its reflection
/// weight there: the dark wheel wells, cabins and lamp backs hold alpha 2..63) leaves the clear's alpha, so the
/// target read as a texture by the 2D overlay (which drops texels under alpha 0.25) shows the face. The menu's car
/// turntable showed the menu's background through those faces before.
#[test]
fn mesh_passes_leave_the_targets_alpha_as_cleared() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (w, h) = (32u32, 32u32);
    // dark texels at alpha 8, 0 and 128: opaque, clipped at 1.5 / 255 (GT3's test), blended
    let mut tex = |rgba: [u8; 4]| {
        r.create_texture(
            &Image {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
            },
            false,
        )
    };
    let (dark, dark2) = (tex([20, 22, 24, 8]).unwrap(), tex([20, 22, 24, 128]).unwrap());
    let mut mat = |texture, alpha| {
        r.create_material(&MaterialDesc {
            texture: Some(texture),
            alpha,
            cull: Cull::None,
            ..MaterialDesc::default()
        })
        .unwrap()
    };
    let opaque = mat(dark, AlphaMode::Opaque);
    let clip = mat(dark, AlphaMode::Clip(1.5 / 255.0));
    let blend = mat(
        dark2,
        AlphaMode::Blend {
            mode: BlendMode::Alpha,
            stp: false,
        },
    );
    let meshes = [
        r.create_mesh(&quad(-1.0, 0.0, 0.0, 1.0, 0.0, [255; 4], opaque))
            .unwrap(),
        r.create_mesh(&quad(0.0, 0.0, 1.0, 1.0, 0.0, [255; 4], clip)).unwrap(),
        r.create_mesh(&quad(-1.0, -1.0, 1.0, 0.0, 0.0, [255; 4], blend))
            .unwrap(),
    ];
    let items: Vec<DrawItem> = meshes.iter().map(|&m| DrawItem::new(m, mat4_identity())).collect();
    let car = r.create_target(w, h).unwrap();
    r.render(
        car,
        &Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: None,
        },
    )
    .unwrap();
    let picture = r.target_texture(car).unwrap();
    // the picture over magenta through the overlay's opaque quad
    let menu = r.create_target(w, h).unwrap();
    r.render(
        menu,
        &Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [1.0, 0.0, 1.0, 1.0],
            items: &[],
            env: None,
        },
    )
    .unwrap();
    let q = [engine_render::Quad2d::sprite(
        picture,
        (0.0, 0.0),
        (0.0, 0.0, w as f32, h as f32),
        [128; 3],
    )];
    r.render_overlay(
        menu,
        &engine_render::Overlay {
            scale: 1,
            origin: [0, 0],
            quads: &q,
        },
    )
    .unwrap();
    let out = r.read_rgba(menu).unwrap();
    let magenta = out
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] < 40 && p[2] > 200)
        .count();
    assert_eq!(magenta, 0, "the menu's background shows through the picture");
    // the faces are there: the opaque and clipped halves dark (as lit), not the clear's black
    for (x, y) in [(w / 4, h / 4), (3 * w / 4, h / 4)] {
        let p = px(&out, w, x, y);
        assert!((10..40).contains(&p[0]) && p[2] < 60, "{x},{y}: {p:?}");
    }
}

/// A screen-door pair (`c` and `-c`) covers each pixel exactly once; `door` 0 hides an item.
#[test]
fn screen_door_pairs_cover_each_pixel_once_and_zero_hides() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = r
        .create_material(&MaterialDesc {
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let near_q = r
        .create_mesh(&quad(-2.0, -2.0, 2.0, 2.0, 0.5, [255, 0, 0, 255], unlit))
        .unwrap();
    let far_q = r
        .create_mesh(&quad(-2.0, -2.0, 2.0, 2.0, 0.0, [0, 0, 255, 255], unlit))
        .unwrap();
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let mut shot = |a: f32, b: f32| {
        let items = [
            DrawItem {
                door: a,
                ..DrawItem::new(near_q, mat4_identity())
            },
            DrawItem {
                door: b,
                ..DrawItem::new(far_q, mat4_identity())
            },
        ];
        let frame = Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 1.0, 0.0, 1.0],
            items: &items,
            env: None,
        };
        r.render(target, &frame).unwrap();
        let out = r.read_rgba(target).unwrap();
        let (mut red, mut blue, mut other) = (0, 0, 0);
        for y in 16..48 {
            for x in 16..48 {
                match px(&out, w, x, y) {
                    [255, 0, 0, _] => red += 1,
                    [0, 0, 255, _] => blue += 1,
                    _ => other += 1,
                }
            }
        }
        (red, blue, other)
    };
    // the near level coming in at 0.25 keeps a quarter of its pixels, the far one going out the rest
    let (red, blue, other) = shot(0.25, -0.25);
    assert_eq!(other, 0);
    assert_eq!(red, 32 * 32 / 4, "{red} {blue}");
    // whole, and hidden
    assert_eq!(shot(1.0, 1.0), (32 * 32, 0, 0));
    assert_eq!(shot(0.0, 1.0), (0, 32 * 32, 0));
}

/// The look's picture is drawn at its scale and comes to the target's size (the box average without the CRT,
/// the tube with it): a red quad on black stays red where it is, the black stays dark.
#[test]
fn the_look_draws_at_its_scale_and_the_tube_last() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = r
        .create_material(&MaterialDesc {
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let q = r
        .create_mesh(&quad(-3.0, -3.0, 0.0, 3.0, 0.0, [200, 40, 40, 255], unlit))
        .unwrap();
    let items = [DrawItem::new(q, mat4_identity())];
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    let (w, h) = (160u32, 120u32);
    let target = r.create_target(w, h).unwrap();
    for crt in [false, true] {
        let look = engine_render::PictureLook {
            scale: 1,
            crt,
            bloom: None,
            dither: false,
            ..Default::default()
        };
        r.render_look(target, &frame, &look).unwrap();
        let out = r.read_rgba(target).unwrap();
        let left = px(&out, w, 30, 60);
        let right = px(&out, w, 130, 60);
        eprintln!("crt {crt}: left {left:?} right {right:?}");
        assert!(
            left[0] > 100 && left[0] > left[1] + 40 && left[0] > left[2] + 40,
            "crt {crt}: {left:?}"
        );
        assert!(right[0] < 40 && right[1] < 40 && right[2] < 40, "crt {crt}: {right:?}");
        if !crt {
            assert!(near(left, [200, 40, 40], 3), "{left:?}");
        }
    }
}

/// With the screen CRT on, a look leaves its own tube out (the picture is the box average) and
/// `crt_target` runs the one tube over the whole target in place: red stays red where it was, black stays dark. On a
/// software adapter (no tube) the target is left as drawn.
#[test]
fn the_screen_crt_runs_once_over_the_whole_target() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = r
        .create_material(&MaterialDesc {
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let q = r
        .create_mesh(&quad(-3.0, -3.0, 0.0, 3.0, 0.0, [200, 40, 40, 255], unlit))
        .unwrap();
    let items = [DrawItem::new(q, mat4_identity())];
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    let (w, h) = (160u32, 120u32);
    let target = r.create_target(w, h).unwrap();
    let look = engine_render::PictureLook {
        scale: 1,
        crt: true,
        bloom: None,
        dither: false,
        ..Default::default()
    };
    r.set_screen_crt(Some(2 * engine_render::STANDARD_LINES));
    r.render_look(target, &frame, &look).unwrap();
    let drawn = r.read_rgba(target).unwrap();
    // the look's own tube is left out: the box average, exactly the color drawn
    assert!(
        near(px(&drawn, w, 30, 60), [200, 40, 40], 3),
        "{:?}",
        px(&drawn, w, 30, 60)
    );
    let ran = r.crt_target(target).unwrap();
    assert_eq!(ran, r.screen_crt_active());
    let out = r.read_rgba(target).unwrap();
    if !ran {
        assert_eq!(out, drawn, "no tube: the target as drawn");
    }
    let (left, right) = (px(&out, w, 30, 60), px(&out, w, 130, 60));
    assert!(
        left[0] > 100 && left[0] > left[1] + 40 && left[0] > left[2] + 40,
        "ran {ran}: {left:?}"
    );
    assert!(right[0] < 40 && right[1] < 40 && right[2] < 40, "ran {ran}: {right:?}");
    // off again: the look's own tube is back where the device has one
    r.set_screen_crt(None);
    assert!(!r.screen_crt_active());
}

/// CRASHFIX: wgpu's own errors and a lost device reach the log sink as they happen; the renderer's ordinary drop
/// at the end is not reported as a lost device.
#[test]
fn a_dropped_renderer_reports_no_lost_device() {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    fn sink(m: &str) {
        SEEN.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(m.to_string());
    }
    let _one = one_device();
    engine_render::set_error_log(sink);
    let Some(mut r) = software() else { return };
    let t = r.create_target(8, 8).unwrap();
    let frame = Frame {
        camera: Camera {
            eye: [0.0, 0.0, 3.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.9,
            near: 0.1,
            center: [0.0, 0.0],
            x_scale: 1.0,
        },
        light: Light::default(),
        exposure: 1.0,
        clear: [0.0, 0.0, 0.0, 1.0],
        items: &[],
        env: None,
    };
    r.render(t, &frame).unwrap();
    r.read_rgba(t).unwrap();
    drop(r);
    let seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(seen.iter().all(|m| !m.contains("device lost")), "{seen:?}");
}

/// A quad in the ground plane y = `y` from `lo` to `hi` (x, z), split along the diagonal `flip` picks (two coplanar
/// quads split differently interpolate depth differently: the case that z-fights).
fn ground(lo: [f32; 2], hi: [f32; 2], y: f32, flip: bool, color: [u8; 4], m: engine_render::MaterialId) -> MeshData {
    let ([x0, z0], [x1, z1]) = (lo, hi);
    let v = |x, z| Vertex {
        position: [x, y, z],
        normal: [0.0, 1.0, 0.0],
        uv: [0.0; 2],
        color,
    };
    MeshData {
        vertices: vec![v(x0, z0), v(x1, z0), v(x1, z1), v(x0, z1)],
        indices: if flip {
            vec![0, 1, 3, 1, 2, 3]
        } else {
            vec![0, 1, 2, 0, 2, 3]
        },
        ranges: vec![Range {
            first: 0,
            count: 6,
            material: m,
        }],
    }
}

#[test]
fn a_decal_on_a_higher_draw_layer_shows_whole_over_its_coplanar_base() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let mat = |r: &mut WgpuRenderer, layer: i8| {
        r.create_material(&MaterialDesc {
            lit: false,
            layer,
            ..Default::default()
        })
        .unwrap()
    };
    // the decal's material made first: sorted by material alone it would draw first and lose the ties
    let decal = mat(&mut r, 1);
    let base = mat(&mut r, 0);
    let under = mat(&mut r, -1);
    let (w, h) = (96u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let cam = Camera {
        eye: [0.0, 0.6, 0.0],
        target: [0.0, 0.0, -28.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.5,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    };
    let shot_from = |r: &mut WgpuRenderer, cam: Camera, meshes: &[MeshData]| {
        let items: Vec<DrawItem> = meshes
            .iter()
            .map(|m| DrawItem::new(r.create_mesh(m).unwrap(), mat4_identity()))
            .collect();
        let frame = Frame {
            camera: cam,
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: None,
        };
        r.render(target, &frame).unwrap();
        r.read_rgba(target).unwrap()
    };
    let shot = |r: &mut WgpuRenderer, meshes: &[MeshData]| shot_from(r, cam, meshes);
    let red = [255, 0, 0, 255];
    let white = [255, 255, 255, 255];
    let blue = [0, 0, 255, 255];
    // a long ground plane seen at a grazing angle, a decal strip on it in the same plane, split the other way
    let road = ground([-3.0, -60.0], [3.0, -2.0], 0.0, false, red, base);
    let line = ground([-1.0, -60.0], [1.0, -2.0], 0.0, true, white, decal);
    let out = shot(&mut r, &[line.clone(), road.clone()]);
    // every pixel of the strip's middle column is the decal, from the near edge to the horizon
    let mut rows = 0;
    for y in 0..h {
        let p = px(&out, w, w / 2, y);
        if near(p, [0, 0, 0], 0) {
            continue;
        }
        rows += 1;
        assert!(near(p, [255, 255, 255], 0), "row {y}: {p:?} (the base showed through)");
    }
    assert!(rows > 20, "the strip covers {rows} rows");
    // the base is drawn beside the strip
    let side = (0..h)
        .map(|y| px(&out, w, w / 2 - 30, y))
        .filter(|p| !near(*p, [0, 0, 0], 0));
    let side: Vec<_> = side.collect();
    assert!(side.iter().any(|p| near(*p, [255, 0, 0], 0)), "{side:?}");

    // a base on layer -1 under a plain material (layer 0): the same order
    let road_under = ground([-3.0, -60.0], [3.0, -2.0], 0.0, false, red, under);
    let line0 = ground([-1.0, -60.0], [1.0, -2.0], 0.0, true, white, base);
    let out = shot(&mut r, &[line0, road_under]);
    for y in 0..h {
        let p = px(&out, w, w / 2, y);
        assert!(near(p, [0, 0, 0], 0) || near(p, [255, 255, 255], 0), "row {y}: {p:?}");
    }

    // the bias is a few depth steps, not a pull: facing the camera 10 m off (the slope term 0), a plate 5 mm in
    // front of a decal on layer 4 (layer 0) hides it as it hides the base. (At grazing angles the slope term grows
    // with the face's depth slope: a step stays under a pixel's depth there.)
    let top = mat(&mut r, 4);
    let wall = quad(-2.0, -2.0, 2.0, 2.0, -10.0, red, base);
    let sign = quad(-1.0, -1.0, 1.0, 1.0, -10.0, white, top);
    let plate = quad(-0.5, -0.5, 0.5, 0.5, -9.995, blue, base);
    let front = Camera {
        eye: [0.0; 3],
        target: [0.0, 0.0, -1.0],
        ..cam
    };
    let out = shot_from(&mut r, front, &[sign.clone(), wall.clone()]);
    assert!(
        near(px(&out, w, w / 2, h / 2), [255, 255, 255], 0),
        "the sign over the wall"
    );
    let out = shot_from(&mut r, front, &[sign, wall, plate]);
    assert!(
        near(px(&out, w, w / 2, h / 2), [0, 0, 255], 0),
        "the plate in front of the sign"
    );
}

/// A `Multiply` blend multiplies what is drawn by the color (the shared car shadow), so overlapping
/// multiplies commute and a white color leaves the picture as it is.
#[test]
fn multiply_blends_multiply_what_is_drawn() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let opaque = r
        .create_material(&MaterialDesc {
            lit: false,
            ..Default::default()
        })
        .unwrap();
    let mul = r
        .create_material(&MaterialDesc {
            lit: false,
            alpha: AlphaMode::Blend {
                mode: BlendMode::Multiply,
                stp: false,
            },
            ..Default::default()
        })
        .unwrap();
    let ground = r
        .create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [200, 100, 40, 255], opaque))
        .unwrap();
    // a half-gray square on the left, a quarter on the right, both over the middle; white over the top
    let left = r
        .create_mesh(&quad(-1.0, -0.5, 0.2, 0.5, 0.1, [128, 128, 128, 255], mul))
        .unwrap();
    let right = r
        .create_mesh(&quad(-0.2, -0.5, 1.0, 0.5, 0.2, [64, 64, 64, 255], mul))
        .unwrap();
    let top = r
        .create_mesh(&quad(-1.0, 0.6, 1.0, 1.0, 0.1, [255, 255, 255, 255], mul))
        .unwrap();
    let items = [ground, left, right, top].map(|m| DrawItem::new(m, mat4_identity()));
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    r.render(
        target,
        &Frame {
            camera: front_camera(),
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: None,
        },
    )
    .unwrap();
    let out = r.read_rgba(target).unwrap();
    let l = px(&out, w, 16, 32);
    let m = px(&out, w, 32, 32);
    let rr = px(&out, w, 48, 32);
    let t = px(&out, w, 32, 12);
    assert!(near(l, [100, 50, 20], 2), "{l:?}");
    assert!(near(rr, [50, 25, 10], 2), "{rr:?}");
    assert!(near(m, [25, 13, 5], 2), "{m:?}");
    assert!(near(t, [200, 100, 40], 1), "{t:?}");
}

#[test]
fn the_coat_reads_the_live_cube_around_the_car() {
    // a coated mirror (black paint, so only the coat
    // shows) in a room: facing the camera it reflects the wall behind the camera (yellow), turned 45 degrees the
    // ceiling (cyan); the mirror itself is not in the cube (it would cover the probe)
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let unlit = r
        .create_material(&MaterialDesc {
            lit: false,
            cull: Cull::None,
            vertex_color: VertexColorMode::Modulate,
            ..Default::default()
        })
        .unwrap();
    let paint = r
        .create_material(&MaterialDesc {
            lit: true,
            base_color: [0.0, 0.0, 0.0, 1.0],
            cull: Cull::None,
            ..Default::default()
        })
        .unwrap();
    // the wall behind the camera (z = 30) and the ceiling (y = 30)
    let behind = r
        .create_mesh(&quad(-60.0, -60.0, 60.0, 60.0, 30.0, [255, 255, 0, 255], unlit))
        .unwrap();
    let mut ceiling = quad(-60.0, -60.0, 60.0, 60.0, 0.0, [0, 255, 255, 255], unlit);
    for v in &mut ceiling.vertices {
        v.position = [v.position[0], 30.0, v.position[1]];
    }
    let ceiling = r.create_mesh(&ceiling).unwrap();
    let flat = r
        .create_mesh(&quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], paint))
        .unwrap();
    let mut tilted = quad(-1.0, -1.0, 1.0, 1.0, 0.0, [255; 4], paint);
    let s = std::f32::consts::FRAC_1_SQRT_2;
    for v in &mut tilted.vertices {
        let (x, t) = (v.position[0], v.position[1]);
        v.position = [x, t * s, -t * s];
    }
    let tilted = r.create_mesh(&tilted).unwrap();
    let (w, h) = (32u32, 32u32);
    let target = r.create_target(w, h).unwrap();
    let camera = Camera {
        eye: [0.0, 0.0, 5.0],
        target: [0.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        fov_y: 0.5,
        near: 0.1,
        center: [0.0, 0.0],
        x_scale: 1.0,
    };
    let mut shot = |mirror| {
        let items = [
            DrawItem::new(behind, mat4_identity()),
            DrawItem::new(ceiling, mat4_identity()),
            DrawItem {
                coat: 1.0,
                coat_cube: 1.0,
                ..DrawItem::new(mirror, mat4_identity())
            },
        ];
        let frame = Frame {
            camera,
            light: Light::default(),
            exposure: 1.0,
            clear: [0.0, 0.0, 0.0, 1.0],
            items: &items,
            env: Some(engine_render::ReflectionEnv {
                sky: None,
                cube: Some(engine_render::LiveCube::at([0.0, 0.0, 0.5])),
            }),
        };
        r.render(target, &frame).unwrap();
        px(&r.read_rgba(target).unwrap(), w, 16, 16)
    };
    let a = shot(flat);
    let b = shot(tilted);
    eprintln!("facing: {a:?}, turned: {b:?}");
    // head-on: yellow 0.886 luma, half saturation, less the 0.3 floor, x 1.4, x the coat's 0.15 face weight x the
    // cube's 0.65 share: (0.085, 0.085, 0.04)
    assert!(near(a, [22, 22, 10], 2), "the wall behind: {a:?}");
    // turned: cyan 0.701 luma, the same steps: (0.03, 0.067, 0.067)
    assert!(near(b, [7, 17, 17], 2), "the ceiling: {b:?}");
}

/// A nearest-filtered material reads only its texture's first level, even when the texture has mips (the PS1 rule,
/// `Filter::Nearest`: no mips). A fence of one-texel wires (white, opaque) and holes (black, alpha 0, as a PS1 page's
/// 0x0000 texels decode) drawn small: from a mip level the holes and wires average to a half-alpha gray that passes
/// the clip and draws a dark solid sheet (GT2's trackside fences); from the first level every pixel is a
/// wire or the background.
#[test]
fn a_nearest_material_reads_only_the_first_level_of_a_mipped_texture() {
    let _one = one_device();
    let Some(mut r) = software() else { return };
    let (tw, th) = (64u32, 64u32);
    let mut rgba = Vec::new();
    for _y in 0..th {
        for x in 0..tw {
            rgba.extend_from_slice(if x % 2 == 0 {
                &[255, 255, 255, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    let tex = r
        .create_texture(
            &Image {
                width: tw,
                height: th,
                rgba,
            },
            true,
        )
        .unwrap();
    let fence = r
        .create_material(&MaterialDesc {
            texture: Some(tex),
            filter: Filter::Nearest,
            wrap: [Wrap::Clamp; 2],
            alpha: AlphaMode::Clip(0.25),
            lit: false,
            vertex_color: VertexColorMode::Ignore,
            ..Default::default()
        })
        .unwrap();
    // about 7 x 7 pixels for 64 x 64 texels: the minified read is mip level 3
    let mesh = r
        .create_mesh(&quad(-0.15, -0.15, 0.15, 0.15, 0.0, [255; 4], fence))
        .unwrap();
    let items = [DrawItem::new(mesh, mat4_identity())];
    let (w, h) = (64u32, 64u32);
    let target = r.create_target(w, h).unwrap();
    let frame = Frame {
        camera: front_camera(),
        light: Light::default(),
        exposure: 1.0,
        clear: [1.0, 0.0, 0.0, 1.0],
        items: &items,
        env: None,
    };
    r.render(target, &frame).unwrap();
    let out = r.read_rgba(target).unwrap();
    let (mut wire, mut other) = (0, Vec::new());
    for y in 26..38 {
        for x in 26..38 {
            let p = px(&out, w, x, y);
            if near(p, [255, 255, 255], 2) {
                wire += 1;
            } else if !near(p, [255, 0, 0], 2) {
                other.push(p);
            }
        }
    }
    assert!(wire > 0, "no wire drawn");
    assert!(
        other.is_empty(),
        "pixels neither wire nor background (a mip level read): {other:?}"
    );
}
