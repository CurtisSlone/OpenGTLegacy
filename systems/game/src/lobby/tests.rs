use super::*;

fn controls() -> Controls {
    Controls { generation: 5, ..Controls::default() }
}

#[test]
fn a_device_takes_the_next_seat_and_brings_its_owner() {
    let mut c = controls();
    // nobody chose a thing: Player 1 (any device) opens it with the second controller
    c.players[2].devices = DeviceSet::pad(0);
    c.players[2].pad.look_back = !c.players[2].pad.look_back;
    let mark = c.players[2].pad;
    assert_eq!(sit(&mut c, 0, Source::Pad(1)), Some(0));
    assert_eq!(c.players[0].devices, DeviceSet::pad(1));
    // the keyboard is free now: it joins; then the first controller, whose player's buttons come with it
    assert_eq!(who(&c, 1, Source::Keyboard), None);
    assert_eq!(sit(&mut c, 1, Source::Keyboard), Some(1));
    assert_eq!(sit(&mut c, 2, Source::Pad(0)), Some(2));
    assert_eq!(c.players[2].pad, mark);
    assert_eq!((who(&c, 3, Source::Keyboard), who(&c, 3, Source::Pad(0))), (Some(1), Some(2)));
    assert_eq!(sit(&mut c, 3, Source::Pad(3)), Some(3));
    assert_eq!(sit(&mut c, 4, Source::Pad(2)), None, "full");
    assert!(c.players.iter().all(|p| p.devices != DeviceSet::ANY));
    // a player who chose a controller in Options opens the lobby with it: it is Player 1's
    let mut c = controls();
    c.players[1].devices = DeviceSet::pad(0);
    assert_eq!(sit(&mut c, 0, Source::Pad(0)), Some(0));
    assert_eq!(c.players[0].devices, DeviceSet::pad(0));
    assert_eq!(c.players[1].devices, DeviceSet::NONE, "any is Player 1's alone");
}

#[test]
fn the_race_waits_for_everyone() {
    let seat = |car, ready| Seat { car, ready, ..Seat::default() };
    let mut l = Lobby {
        seats: vec![seat(Some(0), true)],
        spot: Spot::Start,
        rules: Rules { rivals: 4, ..Rules::default() },
        catch_up: false,
        choosing: None,
        card: (Mode::SingleRace, None, None, None),
        players: controls().players,
    };
    assert!(l.waits().unwrap_err().contains("second player"));
    l.seats.push(seat(None, false));
    assert!(l.waits().unwrap_err().starts_with("Player 2 has no car"));
    l.seats[1] = seat(Some(3), false);
    assert!(l.waits().unwrap_err().starts_with("Player 2 is not ready"));
    l.seats[1].ready = true;
    assert_eq!((l.waits(), l.rivals()), (Ok(()), 4));
    l.seats.push(seat(Some(1), true));
    assert_eq!(l.rivals(), 3, "six cars at most");
    // Player 1 goes around the page
    l.spot = Spot::Course;
    for (d, to) in [
        (Dir::Down, Spot::Car),
        (Dir::Down, Spot::Chip(0)),
        (Dir::Left, Spot::Chip(0)),
        (Dir::Right, Spot::Chip(1)),
        (Dir::Up, Spot::Car),
    ] {
        l.step(d);
        assert_eq!(l.spot, to);
    }
    l.spot = Spot::Chip(CHIPS - 1);
    l.step(Dir::Right);
    assert_eq!(l.spot, Spot::Start);
    l.step(Dir::Left);
    assert_eq!(l.spot, Spot::Chip(CHIPS - 1));
    // an old recording has a chip more
    l.catch_up = true;
    l.step(Dir::Right);
    assert_eq!(l.spot, Spot::Chip(CHIPS));
}
