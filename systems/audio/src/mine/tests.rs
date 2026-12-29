use super::*;

/// A stereo WAV of a tone as loud as `amp`.
fn wav(rate: u32, sides: u16, seconds: f32, amp: f32) -> Vec<u8> {
    let n = (rate as f32 * seconds) as u32;
    let bytes = n * 2 * u32::from(sides);
    let mut b = b"RIFF".to_vec();
    b.extend((36 + bytes).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    b.extend(sides.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2 * u32::from(sides)).to_le_bytes());
    b.extend((2 * sides).to_le_bytes());
    b.extend(b"\x10\0data");
    b.extend(bytes.to_le_bytes());
    for k in 0..n {
        let v = (k as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * amp * 32_767.0;
        (0..sides).for_each(|_| b.extend((v as i16).to_le_bytes()));
    }
    b
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let f = std::env::temp_dir().join(format!("gtl-mine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(f.join("An Album/Disc 1")).unwrap();
        Folder(f)
    }

    fn put(&self, name: &str, b: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, b).unwrap();
        p
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn names_from_files() {
    for (file, name, artist) in [
        ("03 - An Artist - A Song.mp3", "A Song", "An Artist"),
        ("An Artist - A Song - Live.ogg", "A Song - Live", "An Artist"),
        ("03. A Song.flac", "A Song", ""),
        ("07 A Song.flac", "A Song", ""),
        ("99 Songs.mp3", "99 Songs", ""),
        ("1999.mp3", "1999", ""),
        ("a_song.wav", "a song", ""),
        ("12.mp3", "12", ""),
    ] {
        assert_eq!(from_name(Path::new(file)), (name.to_string(), artist.to_string()), "{file}");
    }
    assert_eq!(shown(" A\nSong\0Another "), "A Song");
    assert_eq!(shown("\u{201c}It\u{2019}s\u{201d} \u{2013} H\u{f6}her\u{2026}"), "\"It's\" - H\u{f6}her...");
    assert_eq!((replay_gain("-7.35 dB"), replay_gain("+1.5dB"), replay_gain("loud")), (Some(-7.35), Some(1.5), None));
}

#[test]
fn a_folder_lists_what_can_be_read() {
    let f = Folder::new("list");
    f.put("An Album/Disc 1/02 - B Band - Second.wav", &wav(22_050, 1, 3.0, 0.5));
    f.put("An Album/Disc 1/01 - B Band - First.WAV", &wav(44_100, 2, 2.0, 0.5));
    f.put("An Album/cover.jpg", b"no");
    f.put("short.wav", &wav(44_100, 2, 0.2, 0.5));
    f.put("empty.mp3", b"");
    f.put("noise.ogg", &(0..9000u32).map(|k| (k.wrapping_mul(2_654_435_761) >> 13) as u8).collect::<Vec<_>>());
    f.put("cut.flac", b"fLaC\0\0\0\x22");
    let (songs, said) = list(&f.0);
    let got: Vec<_> = songs.iter().map(|s| (s.shown(), s.seconds)).collect();
    assert_eq!(got, [("First, B Band".to_string(), 2.0), ("Second, B Band".to_string(), 3.0)]);
    for bad in ["short.wav", "empty.mp3", "noise.ogg", "cut.flac"] {
        assert!(said.iter().any(|l| l.contains(bad)), "{bad}: {said:?}");
    }
    assert!(list(&f.0.join("not there")).0.is_empty());
}

#[test]
fn a_file_is_read_whole_and_one_side_plays_on_both() {
    let f = Folder::new("read");
    let path = f.put("a.wav", &wav(22_050, 1, 3.0, 0.5));
    let mut r = FileReader::open(&path).unwrap();
    let mut all = Vec::new();
    while r.read(&mut all).unwrap() {}
    assert_eq!((r.rate(), all.len()), (22_050, 66_150));
    assert!(all.iter().all(|s| s[0] == s[1]) && all.iter().any(|s| s[0] > 16_000));
}

#[test]
fn every_song_is_made_about_as_loud() {
    let f = Folder::new("loud");
    // (a tone's RMS is 3 dB under its peak)
    for (amp, db) in [(0.4126, 0.0), (0.2, 6.0), (1.0, -7.69), (0.0, 0.0)] {
        let path = f.put("a.wav", &wav(44_100, 2, 20.0, amp));
        let song = song(&path).unwrap();
        let got = 20.0 * level(&song).log10();
        assert!((got - db).abs() < 0.1, "{amp}: {got} dB");
    }
    assert_eq!(level(&Song::default()), 1.0);
}
