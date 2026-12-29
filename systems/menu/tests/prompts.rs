//! No text the player reads names a button by itself: the names come from `input::prompt` (`[cross]`, `CROSS`).
//! This reads the sources' string literals (tests and comments left out), the menu's data and the player's README.

use std::path::{Path, PathBuf};

/// The words that name an XInput controller's button wherever they stand.
const NEVER: [&str; 7] = ["LB", "RB", "LT", "RT", "DualSense", "Xbox", "XInput"];
/// A single letter is one when it stands before or after such a word.
const AFTER: [&str; 12] =
    ["to", "then", "select", "selects", "on", "back", "opens", "buys", "picks", "starts", "shows", "goes"];
const BEFORE: [&str; 4] = ["press", "hold", "or", "button"];

/// What in `t` names a button, if anything does.
fn names_a_button(t: &str) -> Option<String> {
    let words: Vec<&str> = t.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str], i: Option<usize>| {
        i.and_then(|i| words.get(i)).is_some_and(|x| list.contains(&x.to_ascii_lowercase().as_str()))
    };
    for (k, w) in words.iter().enumerate() {
        if NEVER.contains(w) {
            return Some((*w).into());
        }
        let colon = || t.contains(&format!("{w}: "));
        if ["A", "B", "X", "Y"].contains(w) && (colon() || has(&AFTER, Some(k + 1)) || has(&BEFORE, k.checked_sub(1))) {
            return Some(format!("{w} in {t:?}"));
        }
    }
    None
}

/// The string literals of Rust source up to its tests: the line, whether it is the first of a pair (as a hint bar's
/// `("A", "Buy")`), the text.
fn literals(src: &str) -> Vec<(usize, bool, String)> {
    let b: Vec<char> = src.split("#[cfg(test)]").next().unwrap_or("").chars().collect();
    let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
    while i < b.len() {
        match b[i] {
            '\n' => line += 1,
            '/' if b.get(i + 1) == Some(&'/') => {
                while i + 1 < b.len() && b[i + 1] != '\n' {
                    i += 1;
                }
            }
            // a character: '"' is no string
            '\'' if b.get(i + 2) == Some(&'\'') => i += 2,
            '\'' if b.get(i + 1) == Some(&'\\') => i += 3,
            '"' => {
                let (at, open) = (line, i > 0 && b[i - 1] == '(');
                let mut t = String::new();
                i += 1;
                while i < b.len() && b[i] != '"' {
                    i += usize::from(b[i] == '\\');
                    if let Some(c) = b.get(i) {
                        line += usize::from(*c == '\n');
                        t.push(*c);
                    }
                    i += 1;
                }
                out.push((at, open && b.get(i + 1) == Some(&','), t));
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn files(d: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if !p.ends_with("tests") {
                files(&p, ext, out);
            }
        } else if p.extension().is_some_and(|x| x == ext) && !p.to_string_lossy().ends_with("tests.rs") {
            out.push(p);
        }
    }
}

#[test]
fn no_text_for_the_player_names_an_xinput_button() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |f: &Path| std::fs::read_to_string(f).unwrap();
    let mut bad = Vec::new();
    let mut rs = Vec::new();
    for d in [
        "systems/menu/src",
        "systems/game/src",
        "systems/hud/src",
        "systems/screens/src",
        "systems/input/src",
        "engine/controller/src",
        "apps/game/src",
    ] {
        files(&root.join(d), "rs", &mut rs);
    }
    assert!(rs.len() > 60, "{} sources", rs.len());
    for f in &rs {
        // the headless script has words of its own (`pad a`); the controllers' driver writes to the log only
        if ["script.rs", "pads.rs", "feed.rs", "same.rs", "playstation/report.rs"].iter().any(|n| f.ends_with(n)) {
            continue;
        }
        for (line, pair, t) in literals(&read(f)) {
            let alone = (pair && ["A", "B", "X", "Y"].contains(&t.as_str())).then(|| t.clone());
            let log = t.starts_with("XInput loaded");
            if let Some(what) = names_a_button(&t).or(alone).filter(|_| !log) {
                bad.push(format!("{}:{line}: {what}", f.display()));
            }
        }
    }
    let mut data = Vec::new();
    files(&root.join("assets/menu"), "json", &mut data);
    for f in &data {
        for (k, l) in read(f).lines().enumerate() {
            let key = l.contains("hint-key") && ["\"A\"", "\"B\"", "\"X\"", "\"Y\""].iter().any(|b| l.contains(b));
            if let Some(what) = l.split('"').find_map(names_a_button).or(key.then(|| l.trim().to_string())) {
                bad.push(format!("{}:{}: {what}", f.display(), k + 1));
            }
        }
    }
    for f in ["apps/game/data/README.txt"] {
        for (k, l) in read(&root.join(f)).lines().enumerate() {
            // (lines that say which of an XInput controller's buttons is which, or name the library)
            if let Some(what) = names_a_button(l).filter(|_| !l.contains("by place") && !l.contains("XInput")) {
                bad.push(format!("{f}:{}: {what}", k + 1));
            }
        }
    }
    assert!(bad.is_empty(), "name buttons with input::prompt (CROSS, L1):\n{}", bad.join("\n"));
}

#[test]
fn the_scan_finds_what_it_is_for() {
    for t in ["LB / RB", "A on its row", "X: try again", "Esc or B", "press A", "B (or RT)"] {
        assert!(names_a_button(t).is_some(), "{t}");
    }
    for t in ["A button or a trigger", "A run costs no day.", "Course B", "L1 / R1", "[cross] on the card", "License A"] {
        assert_eq!(names_a_button(t), None, "{t}");
    }
    let src = "f(\"A\"); // (\"B\", 1)\nv.push((\"A\", \"Buy\")); let q = '\"';\n#[cfg(test)]\n(\"B\", \"Back\")";
    let l = literals(src);
    let l: Vec<_> = l.iter().map(|x| (x.0, x.1, x.2.as_str())).collect();
    assert_eq!(l, [(1, false, "A"), (2, true, "A"), (2, false, "Buy")]);
}
