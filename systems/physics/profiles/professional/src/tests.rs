use super::*;

/// Each version's typed settings are what its recorded text reads as.
#[test]
fn the_typed_settings_are_the_recorded_text() {
    for v in 1..=VERSION {
        let text = knob_text(v).unwrap_or_else(|| panic!("version {v} has no text"));
        assert_eq!(settings(v), Some(text.resolve().unwrap()), "version {v}");
    }
    assert!(settings(0).is_none() && knob_text(0).is_none());
    assert!(settings(VERSION + 1).is_none() && knob_text(VERSION + 1).is_none());
    assert!(modern_core::state::check_rate(RATE).is_ok());
}

/// The newest version is the core's own defaults.
#[test]
fn the_newest_version_is_the_cores_defaults() {
    assert_eq!(settings(VERSION), Some(ModernGlobals::default()));
}
