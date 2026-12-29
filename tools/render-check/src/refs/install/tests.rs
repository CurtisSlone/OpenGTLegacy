use super::*;

#[test]
fn cfg_paths_map_to_this_machine() {
    let d = Path::new("/repo/apps/showroom/data");
    assert_eq!(
        local_path(r"\\wsl.localhost\Ubuntu\opt\ovol\gt1", d),
        PathBuf::from("/opt/ovol/gt1")
    );
    assert_eq!(local_path(r"C:\games\ovol", d), PathBuf::from("/mnt/c/games/ovol"));
    assert_eq!(local_path("shots", d), d.join("shots"));
    assert_eq!(local_path("/abs/x", d), PathBuf::from("/abs/x"));
}
