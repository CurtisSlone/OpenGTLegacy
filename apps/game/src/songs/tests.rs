use super::*;

#[test]
fn an_old_cfgs_music_stays_as_loud() {
    let cfg = |t: &str| -> Vec<(String, String)> {
        t.lines().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.into(), v.into())).collect()
    };
    for (text, now) in [
        ("", None),
        ("sound = on\nmusic = off", None),
        ("volume = 50", Some(50)),
        ("music-volume = 60", Some(48)),
        ("volume = 50\nmusic_volume = 60", Some(30)),
        ("volume = 0", Some(0)),
        ("volume = loud\nmusic-volume = 50", Some(40)),
        ("volume = 50\nmusic-volume = 60\nvolumes = own", None),
    ] {
        assert_eq!(music_volume(&cfg(text)), now, "{text:?}");
    }
}
