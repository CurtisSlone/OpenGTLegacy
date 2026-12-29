use super::*;

#[test]
fn the_cfg_reads_lines_comments_and_repeats() {
    let c = Cfg::parse(
        "# a comment\nshots = out\novol_root = a\n\n  ovol_root =  \\\\wsl.localhost\\x\\gt2  \nbad line\nshots = later\n",
        Path::new("/base"),
    );
    assert_eq!(c.get("shots"), Some("later"));
    assert_eq!(c.all("ovol_root"), vec!["a", "\\\\wsl.localhost\\x\\gt2"]);
    assert_eq!(c.path("shots"), Some(PathBuf::from("/base/later")));
    assert_eq!(
        c.paths(&[], "--ovol-root", "ovol_root"),
        vec![
            PathBuf::from("/base/a"),
            PathBuf::from("/base/\\\\wsl.localhost\\x\\gt2")
        ]
    );
    // arguments replace the file's roots
    let args = vec!["--ovol-root".to_string(), "/x".to_string()];
    assert_eq!(c.paths(&args, "--ovol-root", "ovol_root"), vec![PathBuf::from("/x")]);
    assert_eq!(flag(&args, "--ovol-root").as_deref(), Some("/x"));
    assert_eq!(flag(&args, "--size"), None);
}

#[test]
fn lines_keep_what_is_no_setting_and_drop_the_mark() {
    let (good, bad) = lines("\u{feff}a = 1\n# c\n\nnot a setting\n b=2 \n");
    assert_eq!(good, vec![("a".to_string(), "1".to_string()), ("b".to_string(), "2".to_string())]);
    assert_eq!(bad, vec!["not a setting"]);
}

#[test]
fn the_cache_folder_is_the_callers() {
    // the app's switch names it outright (the variable is one no other test reads)
    let app = CacheNames {
        env: "PATH",
        name: "An App",
        folder: "an-app",
    };
    assert_eq!(cache_dir(&app), std::env::var_os("PATH").map(PathBuf::from));
}
