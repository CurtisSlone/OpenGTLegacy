//! The source rules `cargo xtask check` enforces, as data. To add a rule, add an entry to [`RULES`].

/// What a rule looks for: on each line of a file, or the file itself.
pub enum Find {
    /// The file itself, when its name ends in a dot and one of these endings, in any letter case. The file is
    /// not read; its one hit counts as line 1.
    Ending(&'static [&'static str]),
    /// A line longer than this many characters.
    LongerThan(usize),
    /// Any of these texts anywhere in the line.
    Text(&'static [&'static str]),
    /// Any of these texts where a path starts: not right after a letter, digit or one of `_ - . / \ ~` (so
    /// `/home/` finds `"/home/me"` but not `image/home/`).
    PathStart(&'static [&'static str]),
}

/// What a rule's hits do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Hits beyond the baseline fail the check.
    Error,
    /// Hits are reported, the check still passes.
    Warn,
    /// The rule is not run (an example, or a rule not enforced yet).
    Off,
}

pub struct Rule {
    /// The rule's name, used in messages and as its baseline file's name.
    pub name: &'static str,
    pub find: Find,
    /// The files the rule looks in (globs, `crate::glob`).
    pub files: &'static [&'static str],
    /// Files where the hits are allowed outright (globs).
    pub allowed: &'static [&'static str],
    /// Whether hits already in the tree are accepted up to a count per file, kept in
    /// tools/xtask/baseline/<name>.txt and rewritten by `cargo xtask baseline`.
    pub baseline: bool,
    pub level: Level,
    /// What to do about a hit.
    pub message: &'static str,
}

/// Folders never looked in, by name, anywhere in the tree. `third-party` holds other projects' code, kept as they
/// wrote it.
pub const SKIP_DIRS: [&str; 3] = ["target", ".git", "third-party"];

/// Text files of the workspace (code, docs, build and data files written by hand).
const TEXT: &[&str] = &[
    "**/*.rs",
    "**/*.md",
    "**/*.toml",
    "**/*.json",
    "**/*.sh",
    "**/*.py",
    "**/*.wgsl",
    "**/*.yml",
    "**/*.yaml",
    "**/Makefile",
];

pub const RULES: &[Rule] = &[
    Rule {
        name: "long-lines",
        find: Find::LongerThan(120),
        files: &["**/*.rs", "**/*.md"],
        allowed: &[],
        baseline: true,
        level: Level::Error,
        message: "line longer than 120 characters: wrap it",
    },
    Rule {
        name: "em-dash",
        find: Find::Text(&["\u{2014}"]),
        files: &["**/*.rs", "**/*.md", "**/*.toml"],
        allowed: &[],
        baseline: true,
        level: Level::Error,
        message: "em dash (U+2014): use a colon, a comma, parentheses or two sentences",
    },
    Rule {
        name: "home-path",
        find: Find::PathStart(&["/home/", "/Users/", "C:\\Users\\", "C:\\\\Users\\\\", "C:/Users/"]),
        files: TEXT,
        // (this table names the patterns itself)
        allowed: &["tools/xtask/src/rules.rs"],
        baseline: true,
        level: Level::Error,
        message: "absolute home path: take the folder from an argument or an environment variable",
    },
    // Media and disc files: only files made for this project belong in the tree. `allowed` lists those. The rule
    // reports and does not fail the check.
    Rule {
        name: "media-file",
        find: Find::Ending(&[
            "png", "jpg", "jpeg", "bmp", "gif", "tga", "tim", "tim2", "svg", "glb", "gltf", "obj", "blend", "wav",
            "ogg", "mp3", "flac", "vag", "xa", "adx", "bin", "cue", "iso", "img", "chd", "vol", "dat", "str", "pss",
            "mcd", "mcr", "gt2s", "ovf", "ovi", "rec", "ttf", "otf", "zip", "7z", "gz", "exe", "dll",
        ]),
        files: &["**/*"],
        allowed: &["assets/images/gt-menu-bg.png", "assets/images/title-logo.png"],
        baseline: false,
        level: Level::Warn,
        message: "a media or disc file: keep it only if it was made for this project, then list it in `allowed`",
    },
    // An example of a path ban, not enforced yet: the physics refactor turns it on (Level::Error) once the classic
    // profile is only named inside its own crates.
    Rule {
        name: "classic-profile-outside",
        find: Find::Text(&["profile_classic"]),
        files: &["**/*.rs", "**/Cargo.toml"],
        allowed: &["systems/physics/profiles/classic/**"],
        baseline: false,
        level: Level::Off,
        message: "`profile_classic` is named only inside its profile crates (systems/physics/profiles/classic)",
    },
];

impl Find {
    /// Whether `line` is a hit.
    pub fn hits(&self, line: &str) -> bool {
        match self {
            Find::Ending(_) => false,
            Find::LongerThan(most) => line.chars().count() > *most,
            Find::Text(texts) => texts.iter().any(|t| line.contains(t)),
            Find::PathStart(texts) => texts.iter().any(|t| path_starts(line, t)),
        }
    }
}

impl Find {
    /// Whether the file at `path` is itself a hit.
    pub fn hits_file(&self, path: &str) -> bool {
        let Find::Ending(endings) = self else { return false };
        let name = path.rsplit('/').next().unwrap_or(path);
        name.rsplit_once('.').is_some_and(|(_, e)| endings.iter().any(|x| x.eq_ignore_ascii_case(e)))
    }
}

fn path_starts(line: &str, text: &str) -> bool {
    line.match_indices(text).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || "_-./\\~".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_hit_what_they_should() {
        assert!(Find::LongerThan(3).hits("abcd") && !Find::LongerThan(3).hits("ab\u{2014}"));
        assert!(Find::Text(&["\u{2014}"]).hits("a \u{2014} b"));
        let home = Find::PathStart(&["/home/"]);
        assert!(home.hits("let p = \"/home/me/x\";") && home.hits("/home/a") && home.hits("`/home/a`"));
        assert!(!home.hits("image/gtmode/home/La.png") && !home.hits("~/home/x"));
        let media = Find::Ending(&["png", "gz"]);
        assert!(media.hits_file("a/b.PNG") && media.hits_file("x.tar.gz") && !media.hits("b.png"));
        assert!(!media.hits_file("a/png") && !media.hits_file("a.png/b.rs") && !home.hits_file("/home/a.png"));
    }

    #[test]
    fn rule_names_are_unique_file_names() {
        for (i, r) in RULES.iter().enumerate() {
            assert!(
                r.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                "{}",
                r.name
            );
            assert!(RULES[..i].iter().all(|o| o.name != r.name), "{}", r.name);
        }
    }
}
