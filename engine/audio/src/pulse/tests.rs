use std::sync::mpsc::channel;

use super::*;

#[test]
fn the_source_fills_what_is_asked_and_says_when_it_is_let_go() {
    let (tx, rx) = channel();
    let (etx, errors) = channel();
    let mut f = source(Mixer::new(48_000), rx, etx);
    tx.send(Command::Master(0.5)).unwrap();
    let mut data = vec![7u8; 8 * 100 + 3];
    assert_eq!(f(&mut data), data.len(), "never 0: that would end the stream");
    assert!(data.iter().all(|b| *b == 0), "silence, the odd bytes too");
    assert!(errors.try_recv().is_err());
    drop(f);
    assert!(errors.try_recv().unwrap().ended);
}

/// With a sound server there (this plays silence): opens, plays and closes.
#[test]
#[ignore = "needs a sound server (PULSE_SERVER, or the session's)"]
fn opens_the_servers_default_device() {
    let out = Output::open_later().recv().unwrap().unwrap();
    eprintln!("{}", out.description);
    let heard = std::time::Instant::now();
    while heard.elapsed() < std::time::Duration::from_secs(2) {
        assert_eq!(out.errors(), []);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
