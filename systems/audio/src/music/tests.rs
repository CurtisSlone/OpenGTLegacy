use super::*;
use crate::songs::TitleSongs;

/// Songs that cannot be read: GT2 with `race` race songs and one for the menus.
fn music(race: usize) -> Music {
    let mut songs = vec![Song::default(); race];
    songs.push(Song { plays: Use::Menu, ..Song::default() });
    let songs = Songs { titles: vec![TitleSongs { title: Title::Gt2, songs }], said: Vec::new() };
    Music::new(songs.into(), 48_000, 1.0, 7)
}

fn asks(n: u32, id: Option<SongId>) -> Asks {
    Asks { chosen: (n, id), ..Asks::default() }
}

const RACE: Scene = Scene::Race { title: Title::Gt3, paused: false };

#[test]
fn every_song_comes_once_before_any_comes_again() {
    let mut m = music(5);
    let mut all = Vec::new();
    for _ in 0..20 {
        let id = m.next(Want::Race(Title::Gt3, RaceMusic::Course), &mut |_| {}).unwrap();
        m.last = Some(id);
        all.push(id.song);
    }
    for round in all.chunks(5) {
        let mut r = round.to_vec();
        r.sort();
        assert_eq!(r, [0, 1, 2, 3, 4]);
    }
    assert!(all.windows(2).all(|w| w[0] != w[1]), "{all:?}");
    assert!(all.chunks(5).any(|r| r != [0, 1, 2, 3, 4]), "shuffled");
}

#[test]
fn songs_that_cannot_be_read_are_said_once_and_the_game_goes_on() {
    let mut m = music(3);
    let mut said = Vec::new();
    for _ in 0..2000 {
        m.frame(RACE, asks(0, None), &mut |l| said.push(l));
        if m.bad.len() == 3 && m.now().is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(said.iter().filter(|l| l.contains("left out")).count(), 3, "{said:?}");
    let n = said.len();
    assert!(m.frame(RACE, asks(0, None), &mut |l| said.push(l)).is_empty());
    assert_eq!(said.len(), n);
}

#[test]
fn a_place_changes_the_song_a_pause_holds_it_and_the_page_stops_it() {
    let mut m = music(2);
    let mut frame = |scene, asks| {
        let out = m.frame(scene, asks, &mut |_| {});
        let word = |c: &Command| match c {
            Command::Stream(StreamCommand::Play { .. }) => "play",
            Command::Stream(StreamCommand::Stop { .. }) => "stop",
            Command::Stream(StreamCommand::Hold { on: true, .. }) => "hold",
            Command::Stream(StreamCommand::Hold { on: false, .. }) => "go on",
            _ => "other",
        };
        // (these songs fail when their thread gets to it; here they count as playing)
        if let Some(p) = &mut m.playing {
            p.failed = Arc::default();
        }
        out.iter().map(word).collect::<Vec<_>>()
    };
    assert!(frame(Scene::Quiet, asks(4, None)).is_empty());
    assert_eq!(frame(RACE, asks(4, None)), ["play"]);
    assert_eq!(frame(Scene::Race { title: Title::Gt3, paused: true }, asks(4, None)), ["hold"]);
    assert!(frame(Scene::Race { title: Title::Gt3, paused: true }, asks(4, None)).is_empty());
    assert_eq!(frame(RACE, asks(4, None)), ["go on"]);
    assert_eq!(frame(Scene::Menu, asks(4, None)), ["stop", "play"]);
    // a song chosen on the page, and chosen again
    let song = Some(SongId { title: Title::Gt2, song: 0 });
    assert_eq!(frame(Scene::Menu, asks(5, song)), ["play"]);
    assert_eq!(frame(Scene::Menu, asks(6, song)), ["stop"]);
    assert!(frame(Scene::Menu, asks(6, song)).is_empty(), "the menus stay quiet");
    assert_eq!(frame(Scene::Quiet, asks(6, song)), [""; 0]);
    assert_eq!(frame(RACE, asks(6, song)), ["play"]);
    assert_eq!(frame(Scene::Quiet, asks(6, song)), ["stop"]);
    assert!(m.set_level(0.0).is_empty());
}

/// A device that goes in the middle of a fade closes nothing itself: the song that was fading ends all the same.
#[test]
fn a_song_that_fades_out_ends_with_its_device() {
    let feed = |c: &[Command]| {
        let mut f = c.iter().filter_map(|c| match c {
            Command::Stream(StreamCommand::Play { feed, .. }) => Some(feed.clone()),
            _ => None,
        });
        f.next().expect("a song starts")
    };
    let chosen = Some(SongId { title: Title::Gt2, song: 0 });
    for drop_it in [false, true] {
        let mut m = music(2);
        let stopped = feed(&m.frame(RACE, asks(0, None), &mut |_| {}));
        m.playing.as_mut().unwrap().failed = Arc::default();
        let replaced = feed(&m.frame(Scene::Menu, asks(0, None), &mut |_| {}));
        m.playing.as_mut().unwrap().failed = Arc::default();
        let plays = feed(&m.frame(Scene::Menu, asks(1, chosen), &mut |_| {}));
        let all = [stopped, replaced, plays];
        assert!(all.iter().all(|f| !f.is_closed()), "the mixer still has them");
        if drop_it {
            drop(m);
        } else {
            m.new_device(44_100);
            assert!(m.leaving.is_empty());
        }
        assert!(all.iter().all(|f| f.is_closed()));
    }
}

#[test]
fn at_no_volume_nothing_plays() {
    let mut m = music(2);
    m.set_level(0.0);
    assert!(m.frame(RACE, asks(0, None), &mut |_| {}).is_empty());
    assert!(m.now().is_none());
}

/// The music with counts for what is asked, and songs that count as playing though their threads cannot read them.
struct Player {
    m: Music,
    asks: Asks,
    scene: Scene,
}

impl Player {
    fn new(songs: Songs, scene: Scene) -> Player {
        let mut p = Player { m: Music::new(songs.into(), 48_000, 1.0, 7), asks: Asks::default(), scene };
        p.tick();
        p
    }

    fn tick(&mut self) -> Vec<Command> {
        let out = self.m.frame(self.scene, self.asks, &mut |_| {});
        if let Some(p) = &mut self.m.playing {
            p.failed = Arc::default();
        }
        out
    }

    /// 0: next, 1: previous. The song after it.
    fn skip(&mut self, k: usize) -> SongId {
        self.asks.skips[k] += 1;
        self.tick();
        self.m.now().unwrap()
    }

    /// The song has played `s` seconds.
    fn after(&mut self, s: usize) {
        let feed = Feed::new(48_000 * s);
        feed.write(&vec![[0; 2]; 48_000 * s]);
        let mut mixer = engine_audio::Mixer::new(48_000);
        mixer.apply(Command::Stream(StreamCommand::Play { feed: feed.clone(), level: 1.0, fade: 0.0 }));
        mixer.render(&mut vec![[0.0; 2]; 48_000 * s]);
        self.m.playing.as_mut().unwrap().feed = feed;
    }
}

fn three_titles() -> Songs {
    let song = |plays, artist: &str| Song { plays, artist: artist.into(), ..Song::default() };
    let race = |a: &str| song(Use::Race, a);
    let titles = vec![
        TitleSongs { title: Title::Gt2, songs: vec![race("A"), race("B"), race("C"), song(Use::Menu, "")] },
        TitleSongs { title: Title::Gt3, songs: vec![race("A"), race("Synthetic"), race("daiki kasho"), song(Use::Menu, "")] },
    ];
    Songs { titles, said: Vec::new() }
}

#[test]
fn next_and_previous_go_through_what_plays() {
    let mut p = Player::new(three_titles(), Scene::Race { title: Title::Gt2, paused: false });
    let first = p.m.now().unwrap();
    let second = p.skip(0);
    let third = p.skip(0);
    let mut round = [first, second, third];
    round.sort();
    assert_eq!(round.map(|s| (s.title, s.song)), [0, 1, 2].map(|k| (Title::Gt2, k)), "a round of the race's songs");
    assert_eq!(p.skip(1), second);
    assert_eq!(p.skip(1), first);
    assert_eq!(p.skip(1), first, "none before it: it starts again");
    assert_eq!((p.skip(0), p.skip(0)), (second, third), "and on again in the same order");
    // played for a while: from its start, then the one before
    p.after(4);
    let begun = p.m.playing().unwrap().begun;
    assert!(p.m.playing().unwrap().played > 3.9);
    assert_eq!(p.skip(1), third);
    assert_eq!(p.m.playing().unwrap(), Now { id: third, begun: begun + 1, played: 0.0 });
    assert_eq!(p.skip(1), second);
    // nothing happens where nothing plays
    p.scene = Scene::Quiet;
    p.tick();
    p.asks.skips[0] += 1;
    assert!(p.tick().is_empty());
    // the menus' own tunes, and a menu that was stopped plays again
    p.scene = Scene::Menu;
    p.tick();
    let menu = p.skip(0);
    assert_eq!(menu.song, 3);
    p.asks.chosen = (1, Some(menu));
    p.tick();
    assert!(p.m.now().is_none() && p.tick().is_empty());
    assert_eq!(p.skip(0).song, 3);
}

#[test]
fn a_skip_in_a_pause_waits_at_the_start_of_the_song() {
    let mut p = Player::new(three_titles(), Scene::Race { title: Title::Gt2, paused: true });
    p.asks.skips[0] += 1;
    let out = p.tick();
    assert!(
        matches!(
            &out[..],
            [Command::Stream(StreamCommand::Play { .. }), Command::Stream(StreamCommand::Hold { on: true, fade: 0.0 })]
        ),
        "{out:?}"
    );
    assert!(p.tick().is_empty());
    p.scene = RACE;
    p.scene = Scene::Race { title: Title::Gt2, paused: false };
    assert!(matches!(&p.tick()[..], [Command::Stream(StreamCommand::Hold { on: false, .. })]));
}

#[test]
fn a_chosen_song_skips_along_its_list() {
    let mut p = Player::new(three_titles(), Scene::Menu);
    let id = |title, song| SongId { title, song };
    p.asks.chosen = (1, Some(id(Title::Gt3, 2)));
    p.tick();
    assert_eq!(p.skip(0), id(Title::Gt3, 3), "game music and the menu tune are one list");
    assert_eq!(p.skip(0), id(Title::Gt3, 1), "round its end");
    assert_eq!(p.skip(1), id(Title::Gt3, 3));
    assert!(p.m.chosen());
}

#[test]
fn a_race_plays_the_group_that_is_set() {
    let race = Scene::Race { title: Title::Gt2, paused: false };
    let mut p = Player::new(three_titles(), race);
    let heard = |p: &mut Player| {
        p.tick();
        let mut all: Vec<_> = (0..6).map(|_| p.skip(0)).map(|s| (s.title, s.song)).collect();
        all.sort();
        all.dedup();
        all
    };
    let (gt2, gt3) = (|k| (Title::Gt2, k), |k| (Title::Gt3, k));
    assert_eq!(heard(&mut p), [gt2(0), gt2(1), gt2(2)]);
    p.m.set_race(RaceMusic::Game);
    assert_eq!(heard(&mut p), [gt3(1), gt3(2)], "GT2 has none: the other titles'");
    // the player's own: not listed yet, then none, then one
    p.m.set_race(RaceMusic::Mine);
    p.tick();
    assert!(p.m.now().is_none());
    p.m.set_songs(three_titles().with_mine(Vec::new()).into());
    let mut said = Vec::new();
    p.m.frame(race, p.asks, &mut |l| said.push(l));
    assert!(said.iter().any(|l| l.contains("nothing to play in My Music")), "{said:?}");
    assert_eq!(heard(&mut p), [gt2(0), gt2(1), gt2(2)]);
    p.m.set_songs(three_titles().with_mine(vec![Song::default()]).into());
    assert_eq!(p.skip(0).title, Title::Mine);
    p.m.set_race(RaceMusic::Everything);
    p.tick();
    assert_eq!(p.m.songs.race(Title::Gt2, RaceMusic::Everything).len(), 7);
}
