//! Tests that a recorded menu run replays to the same state.

use menu::Layout;

use super::support::{DEALERS, LAYOUT, game, quiet};
use crate::script::{DEFAULT_SCRIPT, Options, Run};
use crate::Game;

#[test]
fn a_recorded_run_replays_to_the_same_state() {
    let dir = std::env::temp_dir().join(format!("gtl-game-rec-{}", std::process::id()));
    let layout_text = LAYOUT;
    for s in [DEFAULT_SCRIPT, DEALERS] {
        let o = Options {
            display_hz: 60,
            size: (1920, 1080),
            out: dir.clone(),
        };
        let g = game(true);
        let mut r = Run::new(g, None, &o, quiet);
        r.recorder = Some(crate::record::Recorder::create(&dir, &r.game.session, layout_text, &[]).unwrap());
        r.script(s).unwrap();
        let path = r.recorder.as_ref().unwrap().path().to_path_buf();
        r.recorder.take().unwrap().end().unwrap();
        let rec = crate::record::Recording::read(&path).unwrap();
        assert_eq!(rec.ticks(), r.game.clock.tick());
        assert!(!rec.inputs.is_empty());
        // the file the writer thread wrote, line for line: after the header, each tick's input lines, a hash
        // line every 30 ticks, the end line
        let text = std::fs::read_to_string(&path).unwrap();
        let body: Vec<&str> = text
            .lines()
            .skip_while(|l| !l.starts_with("controls "))
            .skip(1)
            .skip_while(|l| l.starts_with("event-plans "))
            .collect();
        let hashes: std::collections::BTreeMap<u64, u64> = rec.hashes.iter().copied().collect();
        let mut want = Vec::new();
        for t in 1..=rec.ticks() {
            if let Some(i) = rec.inputs.get(&t) {
                want.extend(crate::record::input_lines(t, i));
            }
            if let Some(h) = hashes.get(&t) {
                want.push(format!("h {t} {h:016x}"));
            }
        }
        let (et, eh) = rec.end.unwrap();
        want.push(format!("end {et} {eh:016x}"));
        assert_eq!(body, want, "the recording's lines");
        let layout = Layout::from_json(&std::fs::read_to_string(&rec.layout).unwrap()).unwrap();
        let rep = crate::record::replay(&rec, Game::new(rec.session(None), layout), &mut []);
        assert!(rep.exact(), "{:?}", rep.diverged);
        assert!(rep.checked >= 2);
        let ours = r.dump();
        assert!(ours.starts_with(&rep.dump()), "the replay's dump differs");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
