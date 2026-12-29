use super::*;

/// The retail folder when it is there, else the disc's US one; another region's is not taken.
#[test]
fn the_us_database_is_found() {
    let of = |dirs: &[&str]| {
        let files = dirs.iter().map(|d| (format!("GT4.VOL/specdb/{d}/GENERIC_CAR.dbt"), Vec::new()));
        specdb(&title_disc::disc::InMemory(files.collect())).ok()
    };
    assert_eq!(of(&["GT4_PREMIUM_US2560", "GT4_US2560"]).as_deref(), Some(SPECDB));
    assert_eq!(of(&["GT4_PREMIUM_JP2560", "GT4_PREMIUM_US2560"]).as_deref(), Some("GT4.VOL/specdb/GT4_PREMIUM_US2560/"));
    assert_eq!(of(&["GT4_PREMIUM_JP2560"]), None);
}
