//! The draw side: the menu's assets (fonts, background, pictures, turntables) and the tool
//! screens. It reads the draw snapshots the ticks left ([`Shots`]) and draws them at `alpha` between the last two
//! ticks; it never changes the game except through [`GameCommand`]s handed back to the driver, which queues them
//! for the next tick.
//!
//! The Dealerships screen draws from the snapshot's copy of the game's [`menu::dealers::Dealers`] (its catalog shared,
//! not copied: THREADS), so the draw side never reads the game. The menu layout is fixed for a run; the front keeps
//! its own copy.

use input::prompt::{CROSS, START};
use engine_render::{Quad2d, Renderer};
use menu::dealers::CarPanel;
use menu::draw::page::Page;
use menu::draw::{Assets, TextMode, View};
use menu::layout::Align;
use screens::Screens;

use crate::race_draw::RaceDraw;
use crate::snapshot::{Shots, Snapshot};
use crate::split_draw;
use crate::{GameCommand, GameState};

pub type Res<T> = Result<T, String>;

/// The draw side.
pub struct Front {
    /// The text of the menu layout, for a recording's start folder.
    pub layout_text: std::sync::Arc<str>,
    pub assets: Assets,
    /// The Dealerships screen's car panel (its renderer handles; the screen's state stays in the game).
    pub car_panel: CarPanel,
    /// The Garage page's car panel (GARAGE).
    pub garage_panel: CarPanel,
    /// GT Auto's car picture.
    pub gtauto_panel: CarPanel,
    pub events_panel: CarPanel,
    /// The top bar's current car as last written into the layout's bound texts.
    top_applied: Option<crate::garage::TopBar>,
    pub screens: Screens,
    /// The race's course and car on the renderer (loaded on the race's first picture, dropped after it).
    pub race: Option<RaceDraw>,
    /// The menu layout (fixed for a run; the game has the same).
    pub layout: menu::Layout,
    /// The last race frame drawn (the blend's facts, for the logs and the checks).
    pub last_race: Option<crate::snapshot::RaceFrame>,
    /// Arcade Mode's car view (its renderer handles; the page's state stays in the game).
    pub arcade_view: menu::arcade::ArcadeView,
    /// Arcade Mode's course outlines, made off the draw thread as the page asks for them (ARCADE2).
    pub outlines: Outliner,
    /// Arcade Mode's power curves (CARLIST), made the same way for the car picker's highlighted car.
    pub curves: Maker<menu::arcade::PowerCurve>,
    /// The installed content the menu opened (the Arcade page's cars and courses).
    pub roots: Vec<(std::path::PathBuf, std::sync::Arc<ovol::io::Ovol>)>,
    /// The race picture being converted on a worker (its race, the worker): the course and car read and converted
    /// off the draw thread into a recording the draw thread then creates on the renderer ([`Front::race_ready`]).
    race_load: Option<(crate::snapshot::RaceKey, std::thread::JoinHandle<RaceLoad>)>,
    /// The renderer's mark before the race picture's first resource: cleared back to when the race is left, so a
    /// session's races do not pile up in video memory.
    race_mark: Option<engine_render::ResourceMark>,
    /// A race whose picture failed ([`Front::race_failed`]): not tried again, the Loading page shows until it is left.
    race_refused: Option<crate::snapshot::RaceKey>,
    /// Whether the autosaves reach the disk (the window's writer says so).
    pub saves: crate::garage::SaveHealth,
    /// What the Library page shows of the disk (the window's service writes it).
    pub library: crate::library::Status,
    /// The song that plays (the window's sound says so), and every song there is, the player's own among them.
    pub playing: Option<audio::music::Now>,
    pub songs: std::sync::Arc<audio::songs::Songs>,
    /// The Music page with those in it, and the strip that tells the song.
    music_page: crate::music::Shown,
    strip: crate::song_strip::Strip,
    /// The quality level in use (the window says so), for the Options page.
    pub quality: Option<engine_render::Quality>,
    /// The last race's targets, for the next one.
    race_targets: crate::race_draw::SpareTargets,
    /// Wait for the race picture's worker at the first race picture (headless runs: every picture as before).
    pub wait_loads: bool,
    /// The race HUD (HUDPAUSE): its layout (GT2's, `content/titles/gt2/hud/classic.json`; None: it did not read, the
    /// HUD line is drawn instead), the textures made from the Ui2d art and the map they hold, a note logged once.
    hud: Option<hud::Layout>,
    hud_tex: hud::Textures,
    hud_map: Option<String>,
    hud_said: bool,
}

/// GT2's HUD layout (data; the HUD crate is title-neutral).
const GT2_HUD: &str = include_str!("../../../content/titles/gt2/hud/classic.json");

/// What the race picture's worker hands back: the converted race picture, its ids those of `recorded`.
type RaceLoad = (Res<RaceDraw>, engine_render::Deferred);

impl Front {
    /// The menu's assets from what [`menu::load`] read, and the tool screens.
    pub fn new(
        r: &mut dyn Renderer,
        loaded: menu::Loaded,
        text: TextMode,
        screens: Screens,
    ) -> Res<(Front, menu::Layout)> {
        let menu::Loaded { layout, text: layout_text, own, ui, roots } = loaded;
        let assets = Assets::load(r, ui, &layout, own, text, &roots)?;
        Ok((
            Front {
                assets,
                car_panel: CarPanel::default(),
                garage_panel: CarPanel::default(),
                gtauto_panel: CarPanel::default(),
                events_panel: CarPanel::default(),
                top_applied: None,
                screens,
                race: None,
                layout: layout.clone(),
                layout_text: layout_text.into(),
                last_race: None,
                arcade_view: menu::arcade::ArcadeView::default(),
                outlines: Maker::new("arcade-outlines", std::sync::Arc::new(crate::arcade::outline)),
                curves: curve_maker(),
                roots,
                race_load: None,
                race_mark: None,
                race_refused: None,
                saves: Default::default(),
                library: Default::default(),
                playing: None,
                songs: Default::default(),
                music_page: Default::default(),
                strip: Default::default(),
                quality: None,
                race_targets: Default::default(),
                wait_loads: false,
                hud: match hud::Layout::from_json(GT2_HUD) {
                    Ok(l) => Some(l),
                    Err(e) => {
                        crate::race::log(&format!("race HUD: {e}; the HUD line is drawn instead"));
                        None
                    }
                },
                hud_tex: hud::Textures::default(),
                hud_map: None,
                hud_said: false,
            },
            layout,
        ))
    }

    /// The Loading page alone (the window shows it while it measures the computer).
    pub fn loading_page(&mut self, r: &mut dyn Renderer, view: &View) -> Res<Vec<Quad2d>> {
        loading(r, &mut self.assets, &self.layout, view)
    }

    /// Once a display frame, at draw time `t`: the menu's turntables turn (those whose tile shows) while the menu is
    /// the game's state or under a tool screen.
    pub fn turn(&mut self, g: &Snapshot, t: f64) {
        if matches!(g.state, GameState::Menu | GameState::Screen(_)) {
            menu::draw::tick(&mut self.assets, &self.layout, &g.menu, t);
        }
    }

    /// Brings the tool screens in line with the game's state: the tool of a `Screen` state made (first time) and
    /// shown, and put away when the game left it. Returns the kind newly shown and the commands for the next tick
    /// (a tool that cannot be made: back to the menu with a note).
    pub fn sync(&mut self, g: &Snapshot, log: fn(&str)) -> (Option<screens::ScreenKind>, Vec<GameCommand>) {
        let mut cmds = Vec::new();
        let want = match g.state {
            GameState::Screen(k) => Some(k),
            _ => None,
        };
        if want == self.screens.open_kind() {
            return (None, cmds);
        }
        if self.screens.open_kind().is_some() {
            self.screens.back();
        }
        let Some(k) = want else {
            return (None, cmds);
        };
        match self.screens.open(k.name()) {
            Ok(k) => (Some(k), cmds),
            Err(e) => {
                log(&e);
                cmds.push(GameCommand::Note(e, 5.0));
                cmds.push(GameCommand::ScreenBack);
                (None, cmds)
            }
        }
    }

    /// The renderer's resource generation is `generation` (a tool cleared it): the menu's caches made after the mark
    /// are made again, and the Dealerships screen loads its car again.
    pub fn tool_cleared(&mut self, generation: u64) {
        if self.screens.caches_stale(generation) {
            self.assets.forget_caches();
            self.car_panel.forget();
            self.garage_panel.forget();
            self.gtauto_panel.forget();
            self.events_panel.forget();
            self.arcade_view.forget();
            self.hud_tex = hud::Textures::default();
            self.hud_map = None;
        }
    }

    /// The lines of text cut at a page's side since it was last asked, for the log.
    pub fn newly_cut(&mut self) -> &[String] {
        self.assets.newly_cut()
    }

    /// The picture of the newest snapshot at `alpha` (0..1) after its tick, as quads in target pixels: the title,
    /// the menu or the Dealerships screen at the draw time `(tick + alpha) / 30 s`; a race blended between the last
    /// two ticks. A tool screen is drawn by the driver's egui host with [`Front::top_bar`] over it.
    /// Leaving the Dealerships screen drops its car from the renderer. `pointer` (design units): where the window's
    /// pointer is now, to draw the menu's arrow there between ticks (what it is over stays the last tick's).
    pub fn picture(
        &mut self,
        r: &mut dyn Renderer,
        shots: &Shots,
        view: &View,
        alpha: f64,
        pointer: Option<(f32, f32)>,
    ) -> Res<Vec<Quad2d>> {
        let mut quads = self.scene(r, shots, view, alpha, pointer)?;
        // the song that has just begun, over it all
        let g = &shots.cur;
        let now = self.strip.at(self.playing, g.draw_seconds(alpha)).filter(|_| g.host.song_display);
        if let Some((now, song)) = now.and_then(|n| Some((n, self.songs.get(n.id)?)))
            && let Some(place) = crate::song_strip::place(g, self.race_shown(g))
        {
            let mut p = Page::new(r, &mut self.assets, &self.layout, view);
            crate::song_strip::draw(&mut p, place, song, now)?;
            quads.extend(p.finish_overlay());
        }
        Ok(quads)
    }

    /// [`Front::picture`] without the strip.
    fn scene(
        &mut self,
        r: &mut dyn Renderer,
        shots: &Shots,
        view: &View,
        alpha: f64,
        pointer: Option<(f32, f32)>,
    ) -> Res<Vec<Quad2d>> {
        self.assets.keys = shots.cur.keyboard;
        let g = &shots.cur;
        let t = g.draw_seconds(alpha);
        self.sync_top(g);
        // (a restart goes through Loading with the same race: its picture is kept)
        if g.race.is_none() && g.state != GameState::Loading(crate::state::LoadJob::Race) {
            self.race_load = None;
            self.race_refused = None;
            self.end_race(r);
        }
        // another race started from Results: the last one's picture goes first
        if let (GameState::Race(_), Some(s), Some(d)) = (g.state, g.race.as_ref(), self.race.as_ref())
            && !d.is_for(&s.key)
        {
            self.end_race(r);
        }
        let l = &self.layout;
        if !matches!(g.state, GameState::Race(_)) {
            self.last_race = None;
        }
        if g.dealers.is_none() {
            self.car_panel.release(r, &mut self.assets);
        }
        if g.gtauto.is_none() {
            self.gtauto_panel.release(r, &mut self.assets);
        }
        if g.events.is_none() {
            self.events_panel.release(r, &mut self.assets);
        }
        if g.garage.is_none() {
            self.garage_panel.release(r, &mut self.assets);
        }
        if g.arcade.is_none() {
            self.arcade_view.release(r, &mut self.assets);
        }
        match g.state {
            GameState::Boot(_) => {
                let p = Page::new(r, &mut self.assets, l, view);
                Ok(p.finish(None))
            }
            GameState::Title(crate::Title { list: Some(list), .. }) => {
                let m = &g.menu;
                let at = m.pointer.filter(|_| m.pointer_active).map(|p| pointer.unwrap_or(p));
                // (a save that could not be read is told here too)
                let note = m.notes_at(t).last().map(|n| n.text.clone());
                let said = self.library.get().news().or(note);
                menu::title::frame(r, &mut self.assets, l, &list, at, said.as_deref(), view)
            }
            GameState::Title(_) => title(r, &mut self.assets, l, view),
            GameState::Menu | GameState::PreRace if g.gtauto.is_some() => {
                let mut q = match &g.gtauto {
                    Some(s) => {
                        s.0.frame(&mut self.gtauto_panel, &self.roots, r, &mut self.assets, l, &g.menu, t, view)?
                    }
                    None => Vec::new(),
                };
                q.extend(autosave_icon(r, &mut self.assets, l, view, g.saved_at, self.saves.failing(), t)?);
                Ok(q)
            }
            GameState::Menu if g.events.is_some() => {
                let mut q = match &g.events {
                    Some(s) => {
                        self.outlines.ask(&s.0.outline_ids(), &self.roots, self.wait_loads);
                        s.0.frame(
                            &mut self.events_panel,
                            &self.roots,
                            &self.outlines.made,
                            r,
                            &mut self.assets,
                            l,
                            &g.menu,
                            t,
                            view,
                        )?
                    }
                    None => Vec::new(),
                };
                q.extend(autosave_icon(r, &mut self.assets, l, view, g.saved_at, self.saves.failing(), t)?);
                Ok(q)
            }
            GameState::Menu if g.dealers.is_some() => match &g.dealers {
                Some(d) => d.0.frame(&mut self.car_panel, r, &mut self.assets, l, &g.menu, t, view),
                None => Ok(Vec::new()),
            },
            // the Garage page: the menu with the page in its content area
            GameState::Menu if g.garage.is_some() => {
                let mut q = match &g.garage {
                    Some(s) => {
                        let moved;
                        let m = match pointer {
                            Some(p) if g.menu.pointer.is_some() => {
                                let mut shown = g.menu.clone();
                                shown.pointer = Some(p);
                                moved = shown;
                                &moved
                            }
                            _ => &g.menu,
                        };
                        s.0.frame(&mut self.garage_panel, &self.roots, r, &mut self.assets, l, m, t, view)?
                    }
                    None => Vec::new(),
                };
                q.extend(autosave_icon(r, &mut self.assets, l, view, g.saved_at, self.saves.failing(), t)?);
                Ok(q)
            }
            // the Options page, the same way
            GameState::Menu if g.options.is_some() => {
                let mut shown = g.menu.clone();
                if let Some(p) = pointer
                    && shown.pointer.is_some()
                {
                    shown.pointer = Some(p);
                }
                match &g.options {
                    Some(s) if s.1 == crate::options::RowPage::Library => {
                        // (the same rows, with what they say of the disk)
                        let mut page = s.0.clone();
                        let tab = page.tab;
                        // (the page has the rows of the session's generation: the same ones)
                        let has = |key: &str| page.model().tabs.iter().flat_map(|t| &t.sheets).any(|s| s.rows.iter().any(|r| r.key == key));
                        let generation = match (has(crate::library::MOD_KEY_TRACK), has(crate::library::MOD_KEYS_MORE[0])) {
                            (true, _) => crate::library::TRACK_ROW,
                            (false, true) => crate::library::MORE_ROWS,
                            _ => 0,
                        };
                        page.set_model(crate::library::model(&self.library.get(), tab, generation));
                        page.frame(r, &mut self.assets, l, &shown, t, view)
                    }
                    Some(s) if s.1 == crate::options::RowPage::Music => {
                        // (the same rows, with the song that plays)
                        let mut page = s.0.clone();
                        page.set_shared(self.music_page.page(page.model(), &self.songs, self.playing));
                        page.frame(r, &mut self.assets, l, &shown, t, view)
                    }
                    Some(s) if s.1 == crate::options::RowPage::Options && self.quality.is_some() => {
                        // (the same rows, with the quality level in use)
                        let mut page = s.0.clone();
                        page.set_model(crate::options::with_quality(page.model(), g.host.quality, self.quality));
                        page.frame(r, &mut self.assets, l, &shown, t, view)
                    }
                    Some(s) => s.0.frame(r, &mut self.assets, l, &shown, t, view),
                    None => Ok(Vec::new()),
                }
            }
            // the menu; Arcade Mode's page (the focus in the page or in the left column) is the menu with GT2's
            // Arcade screens in the content area
            GameState::Menu | GameState::Arcade => {
                let moved;
                let m = match pointer {
                    Some(p) if g.menu.pointer.is_some() => {
                        let mut shown = g.menu.clone();
                        shown.pointer = Some(p);
                        moved = shown;
                        &moved
                    }
                    _ => &g.menu,
                };
                let q = match &g.arcade {
                    Some(shot) => {
                        self.outlines.ask(&shot.outline_ids(), &self.roots, self.wait_loads);
                        let curve: Vec<String> = shot.curve_id().map(str::to_string).into_iter().collect();
                        self.curves.ask(&curve, &self.roots, self.wait_loads);
                        menu::arcade::frame(
                            &mut self.arcade_view,
                            r,
                            &mut self.assets,
                            l,
                            m,
                            shot,
                            &self.roots,
                            &self.outlines.made,
                            &self.curves.made,
                            t,
                            view,
                        )
                    }
                    None => menu::draw::frame(r, &mut self.assets, l, m, t, view),
                };
                let mut q = q?;
                q.extend(autosave_icon(r, &mut self.assets, l, view, g.saved_at, self.saves.failing(), t)?);
                Ok(q)
            }
            GameState::PreRace => {
                let Some(s) = &g.pre_race else { return loading(r, &mut self.assets, l, view) };
                self.outlines.ask(&s.0.outline_ids(), &self.roots, self.wait_loads);
                let mut q = s.0.frame(&self.outlines.made, r, &mut self.assets, l, &g.menu, t, view)?;
                q.extend(autosave_icon(r, &mut self.assets, l, view, g.saved_at, self.saves.failing(), t)?);
                Ok(q)
            }
            GameState::Screen(_) => Err("a tool screen is drawn by the host".into()),
            GameState::Loading(_) => loading(r, &mut self.assets, l, view),
            GameState::Race(_) => {
                let (Some(s), Some(frame)) = (g.race.as_ref(), shots.race_at(alpha)) else {
                    return Ok(Vec::new());
                };
                if self.race_refused.as_ref() == Some(&s.key) {
                    return loading(r, &mut self.assets, l, view);
                }
                if !self.race.as_ref().is_some_and(|d| d.is_for(&s.key)) {
                    if self.race_mark.is_none() {
                        self.race_mark = Some(r.resource_mark());
                    }
                    let Some(mut d) = race_ready(&mut self.race_load, self.wait_loads, r, &s.key)? else {
                        return loading(r, &mut self.assets, l, view);
                    };
                    for p in &d.problems {
                        crate::race::log(&format!("race picture: {p}"));
                    }
                    if let Some(x) = d.summary() {
                        crate::race::log(&format!("race picture: {x}"));
                    }
                    d.reuse(std::mem::take(&mut self.race_targets));
                    self.race = Some(d);
                }
                let (w, h) = (view.size[0].max(1.0), view.size[1].max(1.0));
                // one player's view fills the picture; in split screen each player has a part of it
                let players = s.others.len() + 1;
                let rects = split_draw::rects(players, w, h);
                let rows = if players > 1 { 2 } else { 1 };
                let mut quads = Vec::new();
                for (p, &[x, y, w, h]) in rects.iter().enumerate() {
                    let (Some(d), Some(v)) = (self.race.as_mut(), frame.views[p].as_ref()) else { continue };
                    let tex = d.picture(r, (p, rows), v, w as u32, h as u32)?;
                    quads.push(Quad2d::sprite(tex, (x, y), (0.0, 0.0, w, h), [128; 3]));
                }
                self.last_race = Some(frame);
                if players > 1 {
                    let gear = (&self.hud, &mut self.hud_tex, &mut self.hud_map);
                    quads.extend(split_screen(r, gear, (&mut self.assets, &mut self.hud_said), l, view, s, &rects)?);
                    return Ok(quads);
                }
                // the HUD in GT2's art over the picture (the line of text when the art is not installed). The view's
                // rectangle: the whole picture (one player; in split screen each player's view gets its own HUD
                // fitted to its rectangle, hud::fit_in)
                if s.hud.shown {
                    let rect = [0.0, 0.0, w, h];
                    let drawn = hud_quads(
                        r,
                        (&self.hud, &mut self.hud_tex, &mut self.hud_map),
                        &self.assets,
                        &s.hud,
                        rect,
                    );
                    match drawn {
                        Ok(q) => quads.extend(q),
                        Err(e) => {
                            if !self.hud_said {
                                self.hud_said = true;
                                crate::race::log(&format!("race HUD: {e}; the HUD line is drawn instead"));
                            }
                            let mut p = Page::new(r, &mut self.assets, l, view);
                            p.text("sub", &s.hud.text, [40.0, l.design[1] - 60.0], Align::Left)?;
                            quads.extend(p.finish_overlay());
                        }
                    }
                }
                // the race's message to the driver, and what to press after the finish
                let saved = g.saved_at.zip(g.race_saved).filter(|(at, tick)| {
                    (*at..*at + SAVED_SECS).contains(&t) && self.saves.race_written(*tick)
                });
                let words = [(s.hud.message.filter(|_| s.hud.shown), 0.72), (saved.map(|_| "Saved"), 0.79), (s.hud.prompt, 0.86)];
                for (word, at) in words {
                    let Some(word) = word.filter(|_| s.hud.pause.is_none()) else { continue };
                    let mut p = Page::new(r, &mut self.assets, l, view);
                    let black = p.color("gt2-black", [0, 0, 0]);
                    let (w, c) = (p.width("sub", word)? + 48.0, l.design[0] * 0.5);
                    let y = l.design[1] * at;
                    p.rect([c - w * 0.5, y, w, 52.0], black, None, false, Some(0.6))?;
                    p.text("sub", word, [c, p.mid_line("sub", y, 52.0)?], Align::Center)?;
                    quads.extend(p.finish_overlay());
                }
                // the pause menu over it all
                if let Some(ps) = &s.hud.pause {
                    let mut ps = ps.clone();
                    if self.saves.race_failing() {
                        for x in ps.rows.iter_mut().flat_map(|x| &mut x.value).filter(|v| v.starts_with("Saved at")) {
                            *x = "Not saved".into();
                        }
                    }
                    let mut p = Page::new(r, &mut self.assets, l, view);
                    menu::pause::draw(&mut p, &ps)?;
                    quads.extend(p.finish_overlay());
                }
                Ok(quads)
            }
            GameState::Results => {
                let mut p = Page::new(r, &mut self.assets, l, view);
                p.background(0.0);
                let cx = l.design[0] * 0.5;
                let table = g.race.as_ref().map(|s| s.table.as_slice()).unwrap_or_default();
                // G6: with a Single Race's table the page starts higher
                let mut y = l.design[1] * if table.is_empty() { 0.3 } else { 0.12 };
                p.text("tile-title-big", "Results", [cx, y], Align::Center)?;
                for line in g.race.as_ref().map(|s| s.results.as_slice()).unwrap_or_default() {
                    y += 60.0;
                    p.text("sub", line, [cx, y], Align::Center)?;
                }
                // G6: a Single Race's places in columns (place, car, time, best lap)
                if !table.is_empty() {
                    let w = l.design[0];
                    let cols = [
                        (w * 0.18, Align::Left),
                        (w * 0.25, Align::Left),
                        (w * 0.68, Align::Right),
                        (w * 0.84, Align::Right),
                    ];
                    y += 80.0;
                    for (k, head) in ["Place", "Car", "Time", "Best lap"].iter().enumerate() {
                        p.text("sub", head, [cols[k].0, y], cols[k].1)?;
                    }
                    // (more than GT2's six: the rows closer together, above the hint)
                    let step = ((l.design[1] * 0.93 - y) / table.len() as f32).min(52.0);
                    let text = if step < 40.0 { "small-label" } else { "sub" };
                    for row in table {
                        y += step;
                        for (k, cell) in row.iter().enumerate() {
                            // (a long car name ends before the time)
                            let cell = if k == 1 {
                                let time = row.get(2).map_or(Ok(0.0), |t| p.width(text, t))?;
                                p.fit(text, cell, cols[2].0 - time - 24.0 - cols[1].0)?
                            } else {
                                cell.to_string()
                            };
                            p.text(text, &cell, [cols[k].0, y], cols[k].1)?;
                        }
                    }
                }
                if let Some(hint) = g.race.as_ref().and_then(|s| s.results_hint) {
                    p.text("sub", hint, [cx, l.design[1] * 0.85], Align::Center)?;
                }
                Ok(p.finish(None))
            }
        }
    }

    /// [`Front::picture`] failed with `e` on snapshot `g`: for a race, its picture is dropped and the command to leave
    /// it returned (the game goes on in the menu). None: not a race, so the error is the caller's.
    pub fn race_failed(&mut self, r: &mut dyn Renderer, g: &Snapshot, e: &str) -> Option<GameCommand> {
        let (GameState::Race(_), Some(s)) = (g.state, g.race.as_ref()) else {
            return None;
        };
        if self.race_refused.as_ref() == Some(&s.key) {
            // the Loading page failed as well
            return None;
        }
        crate::race::log(&format!("race picture: {e}; the race is left"));
        self.race_refused = Some(s.key.clone());
        self.race_load = None;
        self.end_race(r);
        Some(GameCommand::LeaveRace(format!("the race cannot be shown: {e}")))
    }

    /// Drops the race's picture and clears the renderer back to the mark before it (nothing loaded: nothing done).
    /// The menu's textures made since are made again when next drawn; the targets are kept for the next race.
    fn end_race(&mut self, r: &mut dyn Renderer) {
        if let Some(d) = self.race.take() {
            self.race_targets = d.into_targets();
        }
        let Some(m) = self.race_mark.take() else {
            return;
        };
        let held = r.resource_mark();
        self.hud_tex = hud::Textures::default();
        self.hud_map = None;
        match r.clear_resources_to(m) {
            Ok(()) => {
                self.assets.forget_after(m.textures);
                crate::race::log(&format!(
                    "race picture: dropped ({} textures, {} materials, {} meshes; {} textures stay)",
                    held.textures.saturating_sub(m.textures),
                    held.materials.saturating_sub(m.materials),
                    held.meshes.saturating_sub(m.meshes),
                    m.textures
                ));
            }
            Err(e) => crate::race::log(&format!("race picture: clearing it: {e}")),
        }
    }

    /// The top bar's current car, credits and day from the snapshot into the layout's bound texts (`car-name`,
    /// `car-line`, `credits`, `day`), when they changed.
    pub fn sync_top(&mut self, g: &Snapshot) {
        if self.top_applied.as_ref() != Some(&g.top) {
            self.layout.bind("car-name", &g.top.car.0);
            self.layout.bind("car-line", &g.top.car.1);
            self.layout.bind("credits", &g.top.credits);
            self.layout.bind("day", &g.top.day);
            self.top_applied = Some(g.top.clone());
        }
    }

    /// True while the race picture is converted on its worker (the window holds the game's ticks meanwhile, as a
    /// picture drawn on the draw thread held them).
    pub fn race_loading(&self) -> bool {
        self.race_load.is_some()
    }

    /// The picture of `g`'s race is loaded (false: the Loading page shows in its place).
    pub fn race_shown(&self, g: &Snapshot) -> bool {
        match (&g.race, &self.race) {
            (Some(s), Some(d)) => d.is_for(&s.key),
            _ => false,
        }
    }

    /// Whether the pictures go through the screen CRT (its glow asks for light letters, [`menu::draw::Assets::tube`]).
    pub fn set_tube(&mut self, on: bool) {
        self.assets.tube = on;
    }

    /// The menu's top bar alone (over a tool screen), in target pixels.
    pub fn top_bar(&mut self, r: &mut dyn Renderer, view: &View) -> Res<Vec<Quad2d>> {
        let bar = View {
            origin: [view.origin[0], 0.0],
            ..*view
        };
        menu::draw::top_bar(r, &mut self.assets, &self.layout, &bar)
    }

    /// The top bar's height in target pixels (the room a tool screen leaves for it).
    pub fn bar_px(&self, view: &View) -> f32 {
        (menu::draw::bar_height(&self.layout) * view.scale).round()
    }
}

/// The race picture of race `key`: started on a worker the first time (None: still converting, the Loading
/// page shows), created on `r` once the worker is done (converted on `r` at once when no worker can start). The
/// worker records the renderer's creates; when `r` changed meanwhile (another part created or dropped resources),
/// the picture is converted again here.
fn race_ready(
    pending: &mut Option<(crate::snapshot::RaceKey, std::thread::JoinHandle<RaceLoad>)>,
    wait: bool,
    r: &mut dyn Renderer,
    key: &crate::snapshot::RaceKey,
) -> Res<Option<RaceDraw>> {
    if pending.as_ref().is_some_and(|(k, _)| k != key) {
        // another race's worker: left to finish on its own, its picture dropped
        *pending = None;
    }
    if pending.is_none() {
        let rec = engine_render::Deferred::new(r.info(), r.resource_mark());
        let k = key.clone();
        let spawned = std::thread::Builder::new().name("race-picture".into()).spawn(move || {
            let mut rec = rec;
            let ph = draw::loadtime::Phase::start();
            let d = RaceDraw::load(&mut rec, &k);
            ph.done("draw: race picture convert (worker)");
            let ph = draw::loadtime::Phase::start();
            rec.finish();
            ph.done("draw: race picture mip chains (worker)");
            (d, rec)
        });
        match spawned {
            Ok(h) => *pending = Some((key.clone(), h)),
            Err(e) => {
                // no thread: converted here, the draw thread waiting as before the worker
                crate::race::log(&format!(
                    "race picture: no worker thread ({e}); converted on the draw thread"
                ));
                return RaceDraw::load(r, key).map(Some);
            }
        }
    }
    if !wait && !pending.as_ref().is_some_and(|(_, h)| h.is_finished()) {
        return Ok(None);
    }
    let Some((_, h)) = pending.take() else {
        return Ok(None);
    };
    let (d, rec) = h.join().map_err(|_| "race picture worker stopped".to_string())?;
    let d = d?;
    let ph = draw::loadtime::Phase::start();
    let n = rec.len();
    let applied = rec.apply(r);
    ph.done(&format!("draw: race picture upload ({n} creates, draw thread)"));
    match applied {
        Ok(()) => Ok(Some(d)),
        Err(e) => {
            crate::race::log(&format!("race picture: {e}; converted again on the draw thread"));
            RaceDraw::load(r, key).map(Some)
        }
    }
}

/// The HUD's quads in window pixels: the HUD layout drawn from the installed Ui2d art and the course map, fitted
/// to the view's rectangle `rect` (x, y, w, h; [`hud::fit_in`]).
fn hud_quads(
    r: &mut dyn Renderer,
    (layout, tex, tex_map): (&Option<hud::Layout>, &mut hud::Textures, &mut Option<String>),
    a: &Assets,
    s: &crate::snapshot::HudShot,
    rect: [f32; 4],
) -> Res<Vec<Quad2d>> {
    let Some(layout) = layout else {
        return Err("no HUD layout".into());
    };
    if a.standin {
        return Err(format!("no Ui2d record {} installed", layout.ui2d));
    }
    let map_id = s.map.as_ref().map(|m| m.0.art.id.clone());
    if map_id != *tex_map {
        // the map's textures are keyed by image and palette: another course's map needs its own
        *tex = hud::Textures::default();
        *tex_map = map_id;
    }
    let map = s.map.as_ref().map(|m| m.0.as_ref());
    let q = hud::draw_anchored(r, tex, &a.ui, map, layout, &s.state).map_err(|e| e.to_string())?;
    Ok(hud::fit_in(q, layout, rect))
}

/// What split screen draws over its views: each player's HUD and messages, the fourth quarter of three players, the
/// lines between the views and the pause menu over it all.
fn split_screen(
    r: &mut dyn Renderer,
    (layout, tex, tex_map): (&Option<hud::Layout>, &mut hud::Textures, &mut Option<String>),
    (a, said): (&mut Assets, &mut bool),
    l: &menu::Layout,
    view: &View,
    s: &crate::snapshot::RaceShot,
    rects: &[split_draw::Rect],
) -> Res<Vec<Quad2d>> {
    let mut quads = Vec::new();
    let huds = || std::iter::once(&s.hud).chain(s.others.iter().map(|o| &o.hud));
    let mut failed = None;
    for (p, (hud, &rect)) in huds().zip(rects).enumerate() {
        if hud.shown {
            let gear = (layout, &mut *tex, &mut *tex_map);
            match hud_quads(r, gear, a, hud, rect) {
                Ok(q) => quads.extend(q),
                Err(e) => failed = Some(e),
            }
        }
        quads.extend(split_draw::words(r, a, l, view, (p, hud, rect))?);
    }
    if let Some(rect) = split_draw::spare(rects.len(), view.size[0], view.size[1]) {
        quads.extend(split_draw::board(r, a, l, view, s, rect)?);
        let mut hud = s.hud.clone();
        for (k, d) in hud.state.map_dots.iter_mut().enumerate() {
            d.own = k < rects.len();
        }
        let alone = layout.as_ref().and_then(split_draw::map_layout);
        let gear = (&alone, &mut *tex, &mut *tex_map);
        match hud_quads(r, gear, a, &hud, split_draw::map_rect(rect)) {
            Ok(q) => quads.extend(q),
            Err(e) => failed = Some(e),
        }
    }
    if let Some(e) = failed.filter(|_| !std::mem::replace(said, true)) {
        crate::race::log(&format!("race HUD: {e}; split screen draws none"));
    }
    quads.extend(split_draw::lines(r, a, l, view, rects.len())?);
    if let Some(ps) = &s.hud.pause {
        let mut p = Page::new(r, a, l, view);
        menu::pause::draw(&mut p, ps)?;
        quads.extend(p.finish_overlay());
    }
    Ok(quads)
}

/// How long the autosave icon shows after a save was asked, seconds.
const SAVE_ICON_SECS: f64 = 2.0;

/// How long "Saved" shows at a stop, once the race is on the disk.
const SAVED_SECS: f64 = 4.0;

/// The autosave icon (autosave with an icon): under the top bar's right end, a small
/// card outline with a filled label, blinking, and "Saving", for [`SAVE_ICON_SECS`] after a save was asked at
/// `saved` (game time); nothing otherwise. `failed`: the last write did not succeed, so it stays and says "Not saved".
fn autosave_icon(
    r: &mut dyn Renderer,
    a: &mut Assets,
    l: &menu::Layout,
    view: &View,
    saved: Option<f64>,
    failed: bool,
    now: f64,
) -> Res<Vec<Quad2d>> {
    // a save that failed stays shown until one succeeds
    let s = match saved.filter(|s| failed || (now >= *s && now - *s < SAVE_ICON_SECS)) {
        Some(s) => s,
        None => return Ok(Vec::new()),
    };
    let mut p = Page::new(r, a, l, view);
    let amber = p.color("gt2-amber", [247, 148, 0]);
    let black = p.color("gt2-black", [0, 0, 0]);
    let x = l.design[0] - 70.0;
    // under the top bar
    let y = menu::draw::bar_height(l) + 12.0;
    let (said, wide) = if failed { ("Not saved", 172.0) } else { ("Saving", 150.0) };
    p.rect([x - wide, y, wide + 46.0, 44.0], black, None, false, Some(0.75))?;
    // blinking at 2 Hz
    if ((now - s) * 4.0) as i64 % 2 == 0 {
        p.frame([x + 6.0, y + 6.0, 26.0, 32.0], amber, 3.0);
        p.rect([x + 12.0, y + 10.0, 14.0, 9.0], amber, None, false, None)?;
    }
    let line = p.mid_line("small-label", y, 44.0)?;
    p.text("small-label", said, [x - 8.0, line], Align::Right)?;
    Ok(p.finish_overlay())
}

/// The Loading page.
fn loading(r: &mut dyn Renderer, a: &mut Assets, l: &menu::Layout, view: &View) -> Res<Vec<Quad2d>> {
    let mut p = Page::new(r, a, l, view);
    p.background(0.0);
    let c = [l.design[0] * 0.5, l.design[1] * 0.5];
    p.text("sub", "Loading", c, Align::Center)?;
    Ok(p.finish(None))
}

/// The title screen: the background map, the name and "Press Start" (GT2's fonts, the menu's styles).
fn title(r: &mut dyn Renderer, a: &mut Assets, l: &menu::Layout, view: &View) -> Res<Vec<Quad2d>> {
    let keys = a.keys;
    let mut p = Page::new(r, a, l, view);
    p.background(0.0);
    let cx = l.design[0] * 0.5;
    let cy = l.design[1] * 0.5;
    p.text("tile-title-big", "GT LEGACY", [cx, cy - 40.0], Align::Center)?;
    let start = if keys { CROSS } else { START };
    p.text("sub", &format!("Press {start}"), [cx, cy + 40.0], Align::Center)?;
    Ok(p.finish(None))
}

/// The installed content the menu opened.
type Roots = [(std::path::PathBuf, std::sync::Arc<ovol::io::Ovol>)];

/// One finished batch, by content ID.
type Batch<T> = Vec<(String, Option<T>)>;

/// What a [`Maker`] makes for one content ID (None: there is nothing to make for it).
type Make<T> = std::sync::Arc<dyn Fn(&Roots, &str) -> Option<T> + Send + Sync>;

/// Arcade Mode's pictures made off the draw thread, once each by content ID: the course outlines (ARCADE2;
/// [`crate::arcade::outline`]: a course read and presented, 20 to 40 ms) and the cars' power curves (CARLIST;
/// [`crate::arcade::power_curve`]), so that moving through a picker never waits; a headless run (`wait`) makes them
/// at once so every shot has them.
pub struct Maker<T> {
    pub made: std::collections::HashMap<String, Option<T>>,
    worker: Option<std::thread::JoinHandle<Batch<T>>>,
    make: Make<T>,
    name: &'static str,
}

/// The course outlines' maker.
pub type Outliner = Maker<menu::arcade::Outline>;

/// The power curves' maker: GT2's car database read once (on the worker, at the first GT2 car) for GT2's own shown
/// power.
fn curve_maker() -> Maker<menu::arcade::PowerCurve> {
    let classic: std::sync::Arc<std::sync::OnceLock<Option<profile_classic::load::ClassicData>>> = Default::default();
    Maker::new(
        "arcade-curves",
        std::sync::Arc::new(move |roots: &Roots, id: &str| {
            let d = if id.starts_with("gt2-") {
                classic
                    .get_or_init(|| roots.iter().find_map(|(_, o)| profile_classic::load::ClassicData::read(o).ok()))
                    .as_ref()
            } else {
                None
            };
            crate::arcade::power_curve(roots, d, id)
        }),
    )
}

impl<T: Send + 'static> Maker<T> {
    pub fn new(name: &'static str, make: Make<T>) -> Maker<T> {
        Maker {
            made: std::collections::HashMap::new(),
            worker: None,
            make,
            name,
        }
    }

    /// The items of `ids` asked for: the worker's finished batch taken, the missing ones started (or made now when
    /// `wait`).
    pub fn ask(&mut self, ids: &[String], roots: &Roots, wait: bool) {
        if self.worker.as_ref().is_some_and(|w| w.is_finished() || wait)
            && let Some(w) = self.worker.take()
        {
            match w.join() {
                Ok(done) => self.made.extend(done),
                Err(_) => crate::race::log(&format!("arcade: the {} worker stopped", self.name)),
            }
        }
        if self.worker.is_some() {
            return;
        }
        let mut missing: Vec<String> = ids.iter().filter(|id| !self.made.contains_key(*id)).cloned().collect();
        missing.dedup();
        if missing.is_empty() {
            return;
        }
        let roots = roots.to_vec();
        let f = self.make.clone();
        let make = move || {
            missing
                .into_iter()
                .map(|id| {
                    let o = f(&roots, &id);
                    (id, o)
                })
                .collect::<Vec<_>>()
        };
        if wait {
            self.made.extend(make());
        } else {
            match std::thread::Builder::new().name(self.name.into()).spawn(make) {
                Ok(h) => self.worker = Some(h),
                Err(e) => crate::race::log(&format!("arcade: {} worker: {e}", self.name)),
            }
        }
    }
}
