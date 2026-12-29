//! The pause menu (HUDPAUSE; storyboard panel 20): Continue, Restart, Settings, the physics switch and Quit race,
//! drawn over the paused race in GT2's fonts and the menu's colors. Race state: it lives in the race
//! ([`crate::race::RaceSession::pause`]) and moves only on the tick's input, so a recording replays it.
//!
//! The race pauses as GT2 pauses (Start, Esc on the keyboard; the physics model's own pause flag, a paused race does
//! not tick); while it is paused the game reads the pad's and the keyboard's menu actions here and keeps GT2's own
//! two-item pause menu at Continue. Continue hands the model GT2's confirm on that tick (the model leaves its pause
//! as before); Restart and Quit race leave the model as it is and drop the race (Restart builds the same drive
//! again through Loading; Quit race goes back to where the drive started: the page before the race with the same car,
//! settings and grid ([`crate::prerace`]), or without one the event's hall, Arcade Mode or the menu).
//!
//! Keys: Up / Down move (the list wraps), Enter / A choose, Esc / B go back (on the first page:
//! Continue), Start continues from either page; on the Settings page Left / Right change the value under the cursor.

use input::{Dir, MenuAction};

/// The pause menu's page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PausePage {
    #[default]
    Main,
    Settings,
}

/// A row of the first page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseItem {
    Continue,
    Restart,
    Settings,
    /// Classic / Modern (only where the drive allows it: Arcade and practice, not events).
    Physics,
    Quit,
}

/// A row of the Settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingItem {
    Units,
    Hud,
    Back,
}

pub const SETTINGS: [SettingItem; 3] = [SettingItem::Units, SettingItem::Hud, SettingItem::Back];

/// The pause menu's state: the page and the cursors (at rest: the first page, Continue).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseMenu {
    pub page: PausePage,
    pub cursor: u8,
    pub setting: u8,
}

/// What a press in the pause menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseChoice {
    Stay,
    Continue,
    Restart,
    Quit,
    /// The next physics level ([`crate::pad::Controls::turn_physics`]); the drive starts again with it.
    SwitchPhysics,
    Units(hud::Units),
    Hud(bool),
}

/// The first page's rows: the physics switch only when the drive allows it.
pub fn items(physics_switch: bool) -> Vec<PauseItem> {
    let mut v = vec![PauseItem::Continue, PauseItem::Restart, PauseItem::Settings];
    if physics_switch {
        v.push(PauseItem::Physics);
    }
    v.push(PauseItem::Quit);
    v
}

fn step(cursor: u8, n: usize, d: i32) -> u8 {
    let n = n.max(1) as i32;
    (i32::from(cursor) + d).rem_euclid(n) as u8
}

fn other(u: hud::Units) -> hud::Units {
    match u {
        hud::Units::Mph => hud::Units::Kmh,
        hud::Units::Kmh => hud::Units::Mph,
    }
}

impl PauseMenu {
    /// One menu action; `units` and `hud` are the settings now (for the Settings page's changes).
    pub fn apply(&mut self, a: MenuAction, physics_switch: bool, units: hud::Units, hud: bool) -> PauseChoice {
        if a == MenuAction::Start {
            return PauseChoice::Continue;
        }
        match self.page {
            PausePage::Main => {
                let rows = items(physics_switch);
                self.cursor = self.cursor.min(rows.len() as u8 - 1);
                match a {
                    MenuAction::Move(Dir::Up) => self.cursor = step(self.cursor, rows.len(), -1),
                    MenuAction::Move(Dir::Down) => self.cursor = step(self.cursor, rows.len(), 1),
                    MenuAction::Back => return PauseChoice::Continue,
                    MenuAction::Select => {
                        return match rows[usize::from(self.cursor)] {
                            PauseItem::Continue => PauseChoice::Continue,
                            PauseItem::Restart => PauseChoice::Restart,
                            PauseItem::Settings => {
                                self.page = PausePage::Settings;
                                self.setting = 0;
                                PauseChoice::Stay
                            }
                            PauseItem::Physics => PauseChoice::SwitchPhysics,
                            PauseItem::Quit => PauseChoice::Quit,
                        };
                    }
                    _ => {}
                }
                PauseChoice::Stay
            }
            PausePage::Settings => {
                let n = SETTINGS.len();
                let row = SETTINGS[usize::from(self.setting.min(n as u8 - 1))];
                match a {
                    MenuAction::Move(Dir::Up) => self.setting = step(self.setting, n, -1),
                    MenuAction::Move(Dir::Down) => self.setting = step(self.setting, n, 1),
                    MenuAction::Back => self.back(physics_switch),
                    MenuAction::Move(Dir::Left | Dir::Right) | MenuAction::Select => match row {
                        SettingItem::Units => return PauseChoice::Units(other(units)),
                        SettingItem::Hud => return PauseChoice::Hud(!hud),
                        SettingItem::Back if a == MenuAction::Select => self.back(physics_switch),
                        SettingItem::Back => {}
                    },
                    _ => {}
                }
                PauseChoice::Stay
            }
        }
    }

    /// From Settings back to the first page, the cursor on Settings.
    fn back(&mut self, physics_switch: bool) {
        self.page = PausePage::Main;
        self.cursor = items(physics_switch)
            .iter()
            .position(|i| *i == PauseItem::Settings)
            .unwrap_or(0) as u8;
    }
}

#[cfg(test)]
mod tests;
