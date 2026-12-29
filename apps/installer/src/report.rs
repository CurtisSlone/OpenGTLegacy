//! The lines a run writes for the program that started it (the word `report`), and how that program reads them.
//!
//! One line a step on standard output, its words separated by tabs. A title is its folder's name (`gt2`).
//!
//! ```text
//! start   gt2                 the title's install or change begins
//! files   gt2  123            an install: so many files written so far
//! part    gt4  120  822       a mod: so many of so many cars and tracks looked at
//! done    gt2  [WHAT]         the title is installed; WHAT could not be read, when something could not
//! kept    gt2                 the title is installed already and is left as it is
//! added   gt4  61  3          a mod is added: so many cars and so many tracks
//! removed gt4                 a mod is taken out
//! failed  gt2  WHY            the title's install or change failed
//! end     ok | failed WHY     the last line of a run
//! ```
//!
//! [`line`] and [`end_line`] write them; [`Report::read`] reads one back.

use std::io::Write;

use crate::all::TITLES;

/// A field of a line: `s` with no tab or line end in it.
pub(crate) fn field(s: &str) -> String {
    s.split(['\t', '\r', '\n']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Writes one line of `words`, out at once.
pub(crate) fn line(words: &[&str]) {
    let w: Vec<String> = words.iter().map(|w| field(w)).collect();
    println!("{}", w.join("\t"));
    let _ = std::io::stdout().flush();
}

/// Writes the last line of a run.
pub fn end_line(r: &Result<(), String>) {
    match r {
        Ok(()) => line(&["end", "ok"]),
        Err(e) => line(&["end", "failed", e]),
    }
}

/// One line read back. A title is its place in [`TITLES`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// The title's install or change begins.
    Start(usize),
    /// An install has written so many files of the title.
    Files(usize, u32),
    /// A mod: `done` of `of` cars and tracks of the title are looked at.
    Part { title: usize, done: u32, of: u32 },
    /// The title is installed; `missing` says what could not be read.
    Done { title: usize, missing: Option<String> },
    /// The title is left as it is.
    Kept(usize),
    /// A mod is added with so many cars and tracks.
    Added { cars: u32, tracks: u32 },
    /// A mod is taken out.
    Removed,
    /// The title's install or change failed.
    Failed { title: usize, why: String },
    /// The run is over.
    End(Result<(), String>),
}

impl Report {
    /// The line `l` (None: not one of the lines above, or its title is not known). A count that is no number
    /// reads as 0, the `of` of [`Report::Part`] as 1.
    pub fn read(l: &str) -> Option<Report> {
        let w: Vec<&str> = l.split('\t').collect();
        let word = |i: usize| w.get(i).copied().unwrap_or("");
        let count = |i: usize| word(i).parse::<u32>().ok();
        if word(0) == "end" {
            return Some(Report::End(if word(1) == "ok" { Ok(()) } else { Err(word(2).to_string()) }));
        }
        let title = TITLES.iter().position(|t| t.0 == word(1))?;
        Some(match word(0) {
            "start" => Report::Start(title),
            "files" => Report::Files(title, count(2).unwrap_or(0)),
            "part" => Report::Part { title, done: count(2).unwrap_or(0), of: count(3).unwrap_or(1) },
            "done" => Report::Done { title, missing: Some(word(2).to_string()).filter(|w| !w.is_empty()) },
            "kept" => Report::Kept(title),
            "added" => Report::Added { cars: count(2).unwrap_or(0), tracks: count(3).unwrap_or(0) },
            "removed" => Report::Removed,
            "failed" => Report::Failed { title, why: word(2).to_string() },
            _ => return None,
        })
    }

    /// Whether the line `l` only says how far a run is (`files`, `part`): too many to keep in a log.
    pub fn is_progress(l: &str) -> bool {
        ["files", "part"].contains(&l.split('\t').next().unwrap_or(""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_back() {
        assert_eq!(Report::read("start\tgt2"), Some(Report::Start(0)));
        assert_eq!(Report::read("files\tgt1\t7"), Some(Report::Files(1, 7)));
        assert_eq!(Report::read("part\tgt4\t120\t822"), Some(Report::Part { title: 3, done: 120, of: 822 }));
        assert_eq!(Report::read("part\tgt4"), Some(Report::Part { title: 3, done: 0, of: 1 }));
        assert_eq!(Report::read("done\tgt2\t"), Some(Report::Done { title: 0, missing: None }));
        let missing = Some("2 cars".to_string());
        assert_eq!(Report::read("done\tgt3\t2 cars"), Some(Report::Done { title: 2, missing }));
        assert_eq!(Report::read("kept\tgt2"), Some(Report::Kept(0)));
        assert_eq!(Report::read("added\tgt2\t61\t1"), Some(Report::Added { cars: 61, tracks: 1 }));
        assert_eq!(Report::read("removed\tgt4"), Some(Report::Removed));
        let failed = Report::Failed { title: 1, why: "it broke".into() };
        assert_eq!(Report::read("failed\tgt1\tit broke"), Some(failed));
        assert_eq!(Report::read("end\tok"), Some(Report::End(Ok(()))));
        assert_eq!(Report::read("end\tfailed\twhy"), Some(Report::End(Err("why".into()))));
        assert_eq!((Report::read("start\tgt9"), Report::read("I\tgt2\tcheck")), (None, None));
        assert!(Report::is_progress("files\tgt9") && Report::is_progress("part") && !Report::is_progress("end\tok"));
    }
}
