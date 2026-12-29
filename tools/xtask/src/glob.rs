//! File globs for the rule table, matched against paths relative to the workspace root with `/` between folders.
//!
//! `*` matches any run of characters inside one folder or file name, `?` one byte, and `**` as a whole path
//! part matches any number of folders (none included). Everything else matches itself.

/// Whether `path` (such as `systems/physics/src/lib.rs`) matches `glob` (such as `systems/**/*.rs`).
pub fn matches(glob: &str, path: &str) -> bool {
    let globs: Vec<&str> = glob.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    parts_match(&globs, &parts)
}

/// Whether `path` matches any glob of `globs`.
pub fn any(globs: &[&str], path: &str) -> bool {
    globs.iter().any(|g| matches(g, path))
}

fn parts_match(globs: &[&str], parts: &[&str]) -> bool {
    match globs.split_first() {
        None => parts.is_empty(),
        Some((&"**", rest)) => (0..=parts.len()).any(|skip| parts_match(rest, &parts[skip..])),
        Some((g, rest)) => match parts.split_first() {
            Some((p, after)) => name_match(g.as_bytes(), p.as_bytes()) && parts_match(rest, after),
            None => false,
        },
    }
}

fn name_match(glob: &[u8], name: &[u8]) -> bool {
    match glob.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|skip| name_match(rest, &name[skip..])),
        Some((b'?', rest)) => !name.is_empty() && name_match(rest, &name[1..]),
        Some((c, rest)) => name.first() == Some(c) && name_match(rest, &name[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn globs_match_as_documented() {
        assert!(matches("**/*.rs", "main.rs"));
        assert!(matches("**/*.rs", "systems/physics/src/lib.rs"));
        assert!(!matches("**/*.rs", "systems/physics/Cargo.toml"));
        assert!(matches("*.md", "README.md"));
        assert!(!matches("*.md", "notes/TOOLS.md"));
        assert!(matches(
            "systems/physics/profiles/classic/**",
            "systems/physics/profiles/classic/tick/src/lib.rs"
        ));
        assert!(!matches(
            "systems/physics/profiles/classic/**",
            "systems/physics/src/lib.rs"
        ));
        assert!(matches("**/Makefile", "Makefile"));
        assert!(matches("tools/?task/**", "tools/xtask/src/main.rs"));
    }
}
