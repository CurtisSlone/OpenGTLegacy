//! Tests of the tool screens: a Tools tile opens its screen and Back returns to the menu.

use engine_render::{Image, RenderError, Renderer, TextureId};
use input::{MenuAction, Source};
use menu::Menu;
use screens::host::screen_ui;
use screens::{ScreenKind, Screens};

use super::support::{game, layout, run};
use crate::{GameState, TickInput};

#[test]
fn a_tools_tile_enters_its_screen_and_back_leaves_it() {
    let l = layout();
    let tools = l.page_index("Tools").unwrap();
    let mut g = game(true);
    g.tick(TickInput::default(), &mut []);
    g.menu.menu.go_page(&l, tools, g.now());
    let mut i = TickInput::default();
    i.action(MenuAction::Select, Source::Keyboard);
    g.tick(i, &mut []);
    assert_eq!(g.state, GameState::Screen(ScreenKind::Showroom));
    // a key other than back does nothing on a screen; the pad's B (Back) leaves
    let mut i = TickInput::default();
    i.action(MenuAction::Move(input::Dir::Down), Source::Keyboard);
    g.tick(i, &mut []);
    assert_eq!(g.state, GameState::Screen(ScreenKind::Showroom));
    let mut i = TickInput::default();
    i.action(MenuAction::Back, Source::Pad(0));
    g.tick(i, &mut []);
    assert_eq!(g.state, GameState::Menu);
    assert_eq!((g.menu.menu.page, g.menu.menu.selected[tools]), (tools, 0));
}

/// A tool that draws nothing (the OVol Explorer's place in these tests: it lives in tools/, above the game).
struct Stub;
impl engine_ui::Tool for Stub {
    fn frame(&mut self, ui: &mut egui::Ui, _: &mut engine_ui::Gfx<'_>) {
        ui.label("stub");
    }
}

/// A renderer that keeps textures as counts (no GPU); targets are not supported (the tools' 3D views show their
/// error).
#[derive(Default)]
struct Count {
    textures: u32,
}

impl Renderer for Count {
    fn info(&self) -> engine_render::DeviceInfo {
        engine_render::DeviceInfo {
            name: "count".into(),
            backend: "none".into(),
            software: true,
            driver: String::new(),
        }
    }
    fn create_texture(&mut self, _: &Image, _: bool) -> Result<TextureId, RenderError> {
        self.textures += 1;
        Ok(TextureId::from_raw(self.textures - 1))
    }
    fn create_material(&mut self, _: &engine_render::MaterialDesc) -> Result<engine_render::MaterialId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn create_mesh(&mut self, _: &engine_render::MeshData) -> Result<engine_render::MeshId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn clear_resources(&mut self) {
        self.textures = 0;
    }
    fn resource_mark(&self) -> engine_render::ResourceMark {
        engine_render::ResourceMark {
            textures: self.textures,
            ..Default::default()
        }
    }
    fn clear_resources_to(&mut self, m: engine_render::ResourceMark) -> Result<(), RenderError> {
        self.textures = self.textures.min(m.textures);
        Ok(())
    }
    fn create_target(&mut self, _: u32, _: u32) -> Result<engine_render::TargetId, RenderError> {
        Err(RenderError::Invalid("no targets here".into()))
    }
    fn render(&mut self, _: engine_render::TargetId, _: &engine_render::Frame<'_>) -> Result<(), RenderError> {
        Ok(())
    }
    fn render_overlay(
        &mut self,
        _: engine_render::TargetId,
        _: &engine_render::Overlay<'_>,
    ) -> Result<(), RenderError> {
        Ok(())
    }
    fn read_rgba(&mut self, _: engine_render::TargetId) -> Result<Vec<u8>, RenderError> {
        Ok(Vec::new())
    }
    fn target_texture(&mut self, _: engine_render::TargetId) -> Result<TextureId, RenderError> {
        Err(RenderError::Invalid("no".into()))
    }
    fn update_texture(&mut self, _: TextureId, _: u32, _: u32, _: &Image) -> Result<(), RenderError> {
        Ok(())
    }
}

#[test]
fn every_tools_tile_opens_its_screen_and_back_returns_to_it() {
    let l = layout();
    let tools = l.page_index("Tools").unwrap();
    let mut m = Menu::new(&l);
    m.go_page(&l, tools, 0.0);
    let mut screens = Screens::new(Vec::new(), std::env::temp_dir().join("game-test-shots"))
        .with_explorer(Box::new(|_| Box::new(Stub)));
    // the menu's own textures
    let mut r = Count { textures: 5 };
    let mut host = engine_ui::Host::lent(r.resource_mark());
    for (i, t) in l.pages[tools].tiles.iter().enumerate() {
        let kind = ScreenKind::parse(t.screen.as_deref().unwrap()).unwrap();
        m.selected[tools] = i;
        m.apply(&l, MenuAction::Select, Source::Keyboard, 1.0);
        let asked = m.take_screens();
        assert_eq!(asked, vec![kind.name().to_string()]);
        assert_eq!(screens.open(&asked[0]).unwrap(), kind);
        assert!(screens.made(kind));
        // two frames: the panels get their sizes; then a click on "Back to menu"
        let mut button = egui::Rect::NOTHING;
        for _ in 0..2 {
            let input = host.offscreen_input((1600, 900), 1.0, Vec::new());
            let (k, tool) = screens.tool().unwrap();
            let p = host
                .frame(&mut r, input, |ui, gfx| {
                    button = screen_ui(ui, gfx, k, tool, 105.0).button
                })
                .unwrap();
            assert!(!p.meshes.is_empty());
        }
        assert!(button.min.y >= 105.0, "the row is under the top bar: {button:?}");
        let at = button.center();
        let mut back = false;
        for pressed in [true, false] {
            let ev = vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let input = host.offscreen_input((1600, 900), 1.0, ev);
            let (k, tool) = screens.tool().unwrap();
            host.frame(&mut r, input, |ui, gfx| back |= screen_ui(ui, gfx, k, tool, 105.0).back)
                .unwrap();
        }
        assert!(back, "{}: the button goes back", kind.title());
        screens.back();
        assert_eq!(screens.open_kind(), None);
        // the menu is as it was: the Tools page, the tile selected
        assert_eq!((m.page, m.selected[tools], m.panel.as_ref()), (tools, i, None));
        // the menu's textures stayed
        assert!(r.textures >= 5);
    }
    // a second open keeps the tool made the first time
    screens.open("showroom").unwrap();
    assert!(screens.tool().is_some());
    assert!(screens.open("nope").is_err());
}

#[test]
fn the_menu_sees_when_a_tool_cleared() {
    let mut s = Screens::new(Vec::new(), std::path::PathBuf::new());
    assert!(!s.caches_stale(0));
    assert!(s.caches_stale(1));
    assert!(!s.caches_stale(1));
}

/// A tile whose screen opens later in the tick sounds as chosen, not as refused.
#[test]
fn a_tile_that_opens_a_screen_confirms() {
    let mut r = run("connect 0\nwait 0.5\n", 60);
    r.script("pad a\nwait 0.2\n").unwrap();
    assert_eq!(r.game.cues.1, Some(menu::cue::Cue::Confirm));
}
