//! How much of a race's picture is drawn. [`Quality::High`] is the whole picture; a level below it
//! leaves out what costs the most for what it shows.

use crate::probe;

/// A level, the cheapest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    /// Its word in `game.cfg` and in the notes.
    pub fn word(self) -> &'static str {
        match self {
            Quality::Low => "low",
            Quality::Medium => "medium",
            Quality::High => "high",
        }
    }

    /// Its name for the player.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
        }
    }

    pub fn parse(s: &str) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.word() == s.trim())
    }

    /// The level under it.
    pub fn below(self) -> Option<Quality> {
        match self {
            Quality::Low => None,
            Quality::Medium => Some(Quality::Low),
            Quality::High => Some(Quality::Medium),
        }
    }

    /// The race picture's internal scale ([`crate::PictureLook::scale`]) for a view that has 1 / `rows` of the screen's
    /// lines. High: [`crate::picture_scale`]; a software adapter never draws more than that.
    pub fn scale(self, software: bool, rows: u32) -> u32 {
        let high = crate::picture_scale(software);
        let rows = rows.max(1);
        match self {
            Quality::High => (high / rows).max(1),
            Quality::Medium => high.min(3).div_ceil(rows),
            Quality::Low => (high.min(2) / rows).max(1),
        }
    }

    /// The tube over the screen ([`crate::WgpuRenderer::set_screen_crt`]) may run.
    pub fn tube(self) -> bool {
        self > Quality::Low
    }

    /// The glow of bright places ([`crate::PictureLook::bloom`]) is drawn.
    pub fn bloom(self) -> bool {
        self > Quality::Low
    }

    /// Faces of the course around the car drawn anew a picture, for the cars' reflections ([`crate::LiveCube::faces`]);
    /// 0: no such reflections, the sky's alone.
    pub fn cube_faces(self) -> u32 {
        match self {
            Quality::High => probe::CUBE_FACES,
            Quality::Medium => 1,
            Quality::Low => 0,
        }
    }

    /// The rear-view mirror's pixels each way for one on the screen, out of `high`.
    pub fn mirror_samples(self, high: u32) -> u32 {
        if self == Quality::High { high } else { 1 }
    }
}

#[cfg(test)]
mod tests;
