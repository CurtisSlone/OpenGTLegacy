//! The game's states. Only the game changes the state, at the end of a tick. 
//! G0 has Boot, Title, Menu and Screen; G2 adds Loading, Race and Results; PreRace is the
//! page before a race; Replay comes with its step. The race itself (the physics model, its camera) is large and not `Copy`: it lives in
//! [`crate::Game::race`] while the state is `Race` or `Results`, and the state holds only where the race is.

use input::{MenuAction, PointerButton};
use screens::ScreenKind;

/// Boot: what is installed (the catalog read and the settings come later).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Boot {
    /// The installs were looked at.
    pub checked: bool,
}

/// The title screen.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Title {
    /// Ticks without input (the attract demo starts from it later, G8).
    pub idle_ticks: u64,
    /// Its list. None: the title from before it (a recording's, [`crate::pad::Controls::title_list`]), which any press leaves.
    pub list: Option<menu::title::TitleList>,
}

impl std::fmt::Debug for Title {
    /// As the derived form; the list only where there is one, so the dumps from before it keep their text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Title");
        d.field("idle_ticks", &self.idle_ticks);
        if let Some(l) = &self.list {
            d.field("list", l);
        }
        d.finish()
    }
}

impl Title {
    /// Whether `a` leaves the title without a list for the menu: select, start or a click.
    pub fn leaves_on(&self, a: MenuAction) -> bool {
        matches!(
            a,
            MenuAction::Select | MenuAction::Start | MenuAction::PointerPress(PointerButton::Primary)
        )
    }
}

/// Where the game is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    Boot(Boot),
    Title(Title),
    /// The menu (its page, selection and the Dealerships screen are the menu system's state).
    Menu,
    /// A content tool as a screen (the tool itself is draw-side: immediate-mode egui).
    Screen(ScreenKind),
    /// A job before the next state: reading the content catalogs, building a race.
    Loading(LoadJob),
    /// A race ([`crate::Game::race`]): its phase (Holding, Racing, Finishing; Pause over Holding and Racing).
    Race(RaceStep),
    /// The race is over: its result shows until Select, Back or Start.
    Results,
    /// Arcade Mode's car and course select ([`crate::Game::arcade`], G5).
    Arcade,
    /// The page before a race ([`crate::Game::pre`]): the car's settings, the transmission, then the race.
    PreRace,
}

/// What a Loading state does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadJob {
    /// The content catalogs for the Dealerships screen (read once; the screen opens after).
    Catalog,
    /// The same catalogs for the Used Cars screen (the page opens on the day's lot after).
    UsedCars,
    /// The race asked for in [`crate::Game::request`].
    Race,
    /// The same race, built once for the page before it ([`crate::prerace`]): its opponents settled and named.
    PreRace,
    /// The content catalog for Arcade Mode's lists (read once; the select opens after).
    Arcade,
}

/// Where a race is (the physics model's phase, and its pause).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaceStep {
    #[default]
    Holding,
    Racing,
    Finishing,
    Paused,
}

impl RaceStep {
    pub fn name(self) -> &'static str {
        match self {
            RaceStep::Holding => "Race(Holding)",
            RaceStep::Racing => "Race(Racing)",
            RaceStep::Finishing => "Race(Finishing)",
            RaceStep::Paused => "Race(Pause)",
        }
    }
}

impl GameState {
    pub fn name(&self) -> &'static str {
        match self {
            GameState::Boot(_) => "Boot",
            GameState::Title(_) => "Title",
            GameState::Menu => "Menu",
            GameState::Screen(ScreenKind::Showroom) => "Screen(Showroom)",
            GameState::Screen(ScreenKind::CourseRunner) => "Screen(CourseRunner)",
            GameState::Screen(ScreenKind::OvolExplorer) => "Screen(OvolExplorer)",
            GameState::Loading(LoadJob::Catalog) => "Loading(Catalog)",
            GameState::Loading(LoadJob::UsedCars) => "Loading(UsedCars)",
            GameState::Loading(LoadJob::Race) => "Loading(Race)",
            GameState::Loading(LoadJob::Arcade) => "Loading(Arcade)",
            GameState::Loading(LoadJob::PreRace) => "Loading(PreRace)",
            GameState::PreRace => "PreRace",
            GameState::Arcade => "Arcade",
            GameState::Race(s) => s.name(),
            GameState::Results => "Results",
        }
    }
}
