use super::*;

/// An install named by `GTL_SHOWROOM_ROOT` (an OVol install folder): the first few cars load, draw and read,
/// and a scripted run writes its shots.
#[test]
#[ignore = "needs an OVol install (GTL_SHOWROOM_ROOT)"]
fn an_install_sweeps_and_scripts() {
    let root = std::env::var("GTL_SHOWROOM_ROOT").expect("GTL_SHOWROOM_ROOT");
    let roots = content_library::open_roots(&[std::path::PathBuf::from(root)], engine_ui::log);
    let out = std::env::temp_dir().join(format!("showroom-test-{}", std::process::id()));
    let mut app = Showroom::new(roots, out.join("shots"));
    assert!(!app.installed.cars.is_empty());
    let gpu = draw::gpu::from_env().unwrap();
    let opts = SweepOptions {
        sample: 4,
        ..SweepOptions::default()
    };
    let res = sweep(&app, &gpu, &out.join("sweep"), &opts).unwrap();
    assert_eq!(res.len(), app.installed.cars.len());
    let ok = res.iter().filter(|s| s.error.is_none()).count();
    assert!(ok * 10 >= res.len() * 9, "{ok} of {} cars swept", res.len());
    crate::shell::run_script(&mut app, &gpu, (800, 500), &out.join("run"), DEFAULT_SCRIPT).unwrap();
    assert!(out.join("run").read_dir().unwrap().count() >= 2);
    let _ = std::fs::remove_dir_all(&out);
}
