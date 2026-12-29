//! The test scene that times the quality levels, on the software adapter. With none on the machine
//! the test prints why and passes, unless `GTL_RENDER_REQUIRE=1`.

use engine_render::{Quality, RenderError, Renderer, WgpuRenderer};

mod common;

#[test]
fn the_levels_are_timed_and_the_renderer_is_as_before() {
    let mut r = match WgpuRenderer::new(&common::check_options()) {
        Ok(r) => r,
        Err(RenderError::NoAdapter(e)) if std::env::var("GTL_RENDER_REQUIRE").as_deref() != Ok("1") => {
            eprintln!("skipped: no software adapter ({e})");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    r.set_screen_crt(Some(2 * engine_render::STANDARD_LINES));
    let mark = r.resource_mark();
    let t0 = std::time::Instant::now();
    // (fast enough whatever it takes: all three are drawn)
    let m = r.measure(320, 180, f64::INFINITY).unwrap();
    eprintln!("{m:?} in {:?}", t0.elapsed());
    assert!(!m.times.is_empty() && m.times.iter().all(|t| t.ms > 0.0 && t.first_ms > 0.0));
    assert!(m.times.iter().zip(Quality::ALL).all(|(t, q)| t.level == q), "{m:?}");
    assert_eq!((r.resource_mark(), r.quality()), (mark, Quality::High));
    // the first level that is too slow is the last one
    let m = r.measure(320, 180, 0.0).unwrap();
    assert_eq!(m.times.iter().map(|t| t.level).collect::<Vec<_>>(), [Quality::Low]);
    // and the renderer goes on: its next target is the first one
    let t = r.create_target(32, 32).unwrap();
    assert_eq!(format!("{t:?}"), "TargetId(0)");
    assert_eq!(r.read_rgba(t).unwrap().len(), 32 * 32 * 4);
    // a size no device has: an error, and all as before
    assert!(r.measure(1 << 20, 4, 10.0).is_err());
    assert_eq!((r.resource_mark(), r.quality()), (mark, Quality::High));
}
