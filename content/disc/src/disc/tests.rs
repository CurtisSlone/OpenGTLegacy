use super::*;

#[test]
fn a_serial_is_read_or_there_is_none() {
    let mut d = InMemory::default();
    assert_eq!(serial(&d), NO_SERIAL);
    for (cnf, want, boot) in [
        ("BOOT2 = cdrom0:\\SCES_502.94;1\r\nVER = 1.00", "SCES-50294", Some("SCES_502.94")),
        ("BOOT = cdrom:\\SCUS_944.88;1", "SCUS-94488", Some("SCUS_944.88")),
        ("BOOT = cdrom:\\MAIN.EXE;1", NO_SERIAL, Some("MAIN.EXE")),
        ("TCB = 4", NO_SERIAL, None),
    ] {
        d.0.insert("SYSTEM.CNF".into(), cnf.as_bytes().to_vec());
        assert_eq!((serial(&d).as_str(), boot_file(&d).as_deref()), (want, boot), "{cnf}");
    }
}
