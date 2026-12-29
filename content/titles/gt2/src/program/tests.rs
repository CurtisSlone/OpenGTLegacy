use super::*;
use title_disc::disc::InMemory;

#[test]
fn a_later_build_has_its_tables_further_on() {
    assert_eq!(Build::Named.exe(0x8009_1368), 0x8009_1368);
    assert_eq!(Build::Later.exe(0x8009_1368), 0x8009_1670);
    assert_eq!(Build::Later.exe(0x8009_0ED0), 0x8009_118C);
    assert_eq!(Build::Later.overlay(0, 0x8002_F5DC), 0x8002_F630);
    assert_eq!(Build::Later.overlay(2, 0x8004_F518), 0x8004_F6EC);
    assert_eq!(Build::Later.overlay(4, 0x8005_2084), 0x8005_2100);
    assert_eq!(Build::Named.overlay(4, 0x8005_2084), 0x8005_2084);
}

#[test]
fn the_program_is_the_usual_file_or_the_one_that_boots() {
    let mut d = InMemory::default();
    assert!(name(&d).is_err());
    d.0.insert("SYSTEM.CNF".into(), b"BOOT = cdrom:\\SLUS_000.01;1\r\n".to_vec());
    assert!(name(&d).is_err(), "it names a file that is not there");
    d.0.insert("SLUS_000.01".into(), b"not a program".to_vec());
    assert_eq!(name(&d).unwrap(), "SLUS_000.01");
    assert!(read(&d).unwrap_err().0.contains("not a PS-X EXE"));
    d.0.insert(USUAL.into(), b"PS-X EXE".to_vec());
    assert_eq!(name(&d).unwrap(), USUAL);
    assert!(read(&d).is_err(), "a short program is an error, not a panic");
}
