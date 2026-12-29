use super::*;

fn check(b: &[u8]) -> Result<String, String> {
    let s = String::from_utf8(b.to_vec()).map_err(|e| e.to_string())?;
    if s.starts_with("ok") { Ok(s) } else { Err("bad".into()) }
}

#[test]
fn writes_keep_one_backup_and_reads_fall_back_to_it() {
    let dir = std::env::temp_dir().join(format!("engine-storage-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store::new(&dir);
    assert_eq!(s.read("a", check), Ok(None));
    s.write("a", b"ok 1").unwrap();
    assert!(!s.backup_path("a").exists());
    s.write("a", b"ok 2").unwrap();
    assert_eq!(std::fs::read(s.backup_path("a")).unwrap(), b"ok 1");
    let r = s.read("a", check).unwrap().unwrap();
    assert_eq!((r.value.as_str(), r.from), ("ok 2", Origin::File));
    // a damaged file: the backup is read, and why is said
    std::fs::write(s.path("a"), b"damaged").unwrap();
    let r = s.read("a", check).unwrap().unwrap();
    assert_eq!((r.value.as_str(), r.from), ("ok 1", Origin::Backup));
    assert!(r.refused.unwrap().ends_with("bad"));
    // both damaged: an error naming both
    std::fs::write(s.backup_path("a"), b"also").unwrap();
    assert!(s.read("a", check).is_err());
    // set aside: both keep their bytes through later writes, and a second time takes the next numbers
    let moved = s.set_aside("a", true).unwrap();
    assert_eq!(moved, vec![dir.join("a.unread-1"), dir.join("a.unread-2")]);
    for k in 0..3 {
        s.write("a", format!("ok new {k}").as_bytes()).unwrap();
    }
    assert_eq!(std::fs::read(&moved[0]).unwrap(), b"damaged");
    assert_eq!(std::fs::read(&moved[1]).unwrap(), b"also");
    assert_eq!(s.set_aside("a", false).unwrap(), vec![dir.join("a.unread-3")]);
    assert_eq!(s.set_aside("a", false).unwrap(), Vec::<PathBuf>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A write that fails at any step leaves the file as it was, and one after it works.
#[cfg(unix)]
#[test]
fn a_write_that_fails_leaves_the_file_in_place() {
    let dir = std::env::temp_dir().join(format!("engine-storage-fails-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store::new(&dir);
    s.write("a", b"ok 1").unwrap();
    s.write("a", b"ok 2").unwrap();
    // (a folder with something in it in the way of each step: no rename replaces it)
    for (way, backup) in [("a.tmp", "ok 1"), ("a.bak.tmp", "ok 1"), ("a.bak", "")] {
        let _ = std::fs::rename(dir.join(way), dir.join("kept"));
        std::fs::create_dir_all(dir.join(way).join("x")).unwrap();
        assert!(s.write("a", b"ok 3").is_err(), "{way}");
        assert_eq!(std::fs::read(s.path("a")).unwrap(), b"ok 2", "{way}");
        std::fs::remove_dir_all(dir.join(way)).unwrap();
        let _ = std::fs::rename(dir.join("kept"), dir.join(way));
        if !backup.is_empty() {
            assert_eq!(std::fs::read(s.backup_path("a")).unwrap(), backup.as_bytes(), "{way}");
        }
    }
    // the last step: the new file cannot take the old one's place
    let r = s.write_by("a", b"ok 3", |from, to| {
        assert!(s.path("a").exists(), "never missing");
        if to == s.path("a") { Err(std::io::Error::other("held")) } else { std::fs::rename(from, to) }
    });
    assert!(r.is_err());
    assert_eq!(std::fs::read(s.path("a")).unwrap(), b"ok 2");
    assert_eq!(std::fs::read(s.backup_path("a")).unwrap(), b"ok 2");
    s.write("a", b"ok 4").unwrap();
    s.write("a", b"ok 5").unwrap();
    assert_eq!(std::fs::read(s.backup_path("a")).unwrap(), b"ok 4");
    let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["a", "a.bak"], "nothing beside them");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn create_never_writes_over_and_remove_takes_both() {
    let dir = std::env::temp_dir().join(format!("engine-storage-create-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store::new(&dir);
    s.create("a", b"ok 1").unwrap();
    assert!(s.create("a", b"ok 2").is_err());
    s.write("a", b"ok 2").unwrap();
    s.rewrite("a", b"ok 3").unwrap();
    assert_eq!(std::fs::read(s.backup_path("a")).unwrap(), b"ok 1");
    std::fs::remove_file(s.path("a")).unwrap();
    assert!(s.create("a", b"ok 4").is_err(), "its backup is there");
    s.rewrite("a", b"ok 5").unwrap();
    std::fs::write(s.path("b"), b"ok").unwrap();
    s.remove("a").unwrap();
    assert!(s.remove("a").is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "b alone");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_the_system_will_not_read_falls_back_to_the_backup() {
    let dir = std::env::temp_dir().join(format!("engine-storage-unreadable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store::new(&dir);
    // (a folder in the file's place stands in for a file another program holds)
    std::fs::create_dir_all(s.path("a")).unwrap();
    assert!(s.read("a", check).is_err());
    std::fs::write(s.backup_path("a"), b"ok 1").unwrap();
    let r = s.read("a", check).unwrap().unwrap();
    assert_eq!((r.value.as_str(), r.from), ("ok 1", Origin::Backup));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_load_sets_aside_what_was_refused() {
    let dir = std::env::temp_dir().join(format!("engine-storage-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store::new(&dir);
    assert_eq!(s.load("a", check), Settled::Nothing);
    s.write("a", b"ok 1").unwrap();
    s.write("a", b"ok 2").unwrap();
    assert_eq!(s.load("a", check), Settled::File("ok 2".into()));
    // a refused file: the backup's value, and the file is moved aside (the backup stays)
    std::fs::write(s.path("a"), b"damaged").unwrap();
    let Settled::Refused { value, why, moved } = s.load("a", check) else { panic!("not refused") };
    assert_eq!(value.as_deref(), Some("ok 1"));
    assert!(why.ends_with("bad"), "{why}");
    assert_eq!(moved, Ok(vec![dir.join("a.unread-1")]));
    assert!(s.backup_path("a").exists());
    // both refused: no value, both moved aside
    std::fs::write(s.path("a"), b"damaged").unwrap();
    std::fs::write(s.backup_path("a"), b"also").unwrap();
    let Settled::Refused { value, moved, .. } = s.load("a", check) else { panic!("not refused") };
    assert_eq!(value, None);
    assert_eq!(moved, Ok(vec![dir.join("a.unread-2"), dir.join("a.unread-3")]));
    assert_eq!(s.load("a", check), Settled::Nothing);
    // a read that is stopped is not tried again
    std::fs::write(s.path("a"), b"damaged").unwrap();
    let reads = std::cell::Cell::new(0);
    let count = |b: &[u8]| {
        reads.set(reads.get() + 1);
        check(b)
    };
    assert!(s.read_again("a", count, || true).is_err());
    assert_eq!(reads.get(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn again_stops_at_the_first_result_accepted() {
    let mut n = 0;
    let r = again(
        || {
            n += 1;
            n
        },
        |&n| n == 2,
    );
    assert_eq!((r, n), (2, 2));
    let mut n = 0;
    again(|| n += 1, |_| false);
    assert_eq!(n, 1 + RETRIES);
}
