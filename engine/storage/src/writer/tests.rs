use super::*;

const OTHER: Kind = Kind::new(0);
const CFG: Kind = Kind::new(1);
const RECORDING: Kind = Kind::new(2);
const LOG: Kind = Kind::bounded(3);

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("gtl-writes-{name}-{}", std::process::id()))
}

#[test]
fn appends_land_in_order_and_flush_waits_for_them() {
    let p = tmp("order");
    let t = Target::create(&p, OTHER).unwrap();
    let mut want = Vec::new();
    for k in 0..2000 {
        let l = format!("line {k}\n");
        want.extend_from_slice(l.as_bytes());
        t.append(l.into_bytes());
        if k == 1000 {
            let q = p.clone();
            run(OTHER, move || {
                let _ = std::fs::metadata(&q);
            });
        }
    }
    assert!(flush(Duration::from_secs(10)));
    assert_eq!(std::fs::read(&p).unwrap(), want);
    let _ = std::fs::remove_file(&p);
}

#[test]
fn a_job_runs_after_the_bytes_before_it() {
    let p = tmp("job");
    let t = Target::create(&p, CFG).unwrap();
    t.append(b"first\n".to_vec());
    let (q, seen) = (p.clone(), Arc::new(Mutex::new(String::new())));
    let s = seen.clone();
    run(CFG, move || {
        *lock(&s) = std::fs::read_to_string(&q).unwrap_or_default();
    });
    assert!(t.flush(Duration::from_secs(10)));
    assert_eq!(*lock(&seen), "first\n");
    let _ = std::fs::remove_file(&p);
}

#[test]
fn writes_are_counted_by_file_and_thread() {
    let a = Counts::now();
    let p = tmp("count");
    let t = Target::create(&p, RECORDING).unwrap();
    t.append(b"x\n".to_vec());
    assert!(flush(Duration::from_secs(10)));
    let d = Counts::now().since(&a);
    let role = if writer().is_some() {
        Role::Writer
    } else {
        Role::current()
    };
    assert!(d.get(RECORDING, role).0 >= 1, "{d:?}");
    let _ = std::fs::remove_file(&p);
}

#[test]
fn a_kind_is_a_slot_and_whether_it_is_bounded() {
    assert_eq!((LOG.slot(), LOG.bounded, OTHER.bounded), (3, true, false));
    assert_eq!(Kind::new(200).slot(), MAX_KINDS - 1);
}
