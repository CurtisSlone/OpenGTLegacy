//! The beam lines the screen CRT scans each screen as (CRTALL): the renderer's tube takes the count from its
//! caller ([`engine_render::WgpuRenderer::set_screen_crt`]).

/// The race's picture: 240 lines, as it is drawn ([`draw::PICTURE_LINES`]).
pub const RACE_LINES: u32 = draw::PICTURE_LINES;

/// Every other screen (the menus, the title, Loading and the tool screens are drawn at the window's size for a
/// 1920 x 1080 design; GT2's own menus are 480-line pictures).
pub const SCREEN_LINES: u32 = 480;

/// The beam lines of a screen: the race's [`RACE_LINES`], the other screens' [`SCREEN_LINES`].
pub fn screen_lines(racing: bool) -> u32 {
    if racing { RACE_LINES } else { SCREEN_LINES }
}
