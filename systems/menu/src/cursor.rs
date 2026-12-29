//! The game's own mouse cursor (the game's art, made here). GT2 has no mouse pointer; its nearest art is the race HUD's
//! direction arrows (`arrow-left` / `arrow-right` in the Ui2d record: a light gray solid triangle with a hard black
//! outline and no shading). The cursor is an arrow in that style: a solid light fill, a one-texel black outline and
//! a darker lower edge. One shape for idle and hover; over something clickable the fill turns GT2's orange menu ink.
//! One RGBA image holds both colorings side by side; alpha 0 is the PS1's transparent texel.

/// `#` the outline, `o` the fill, `s` the fill's darker edge, `.` transparent. The hot spot is the top left texel.
const ARROW: [&str; 17] = [
    "##.........",
    "#o#........",
    "#oo#.......",
    "#ooo#......",
    "#oooo#.....",
    "#ooooo#....",
    "#oooooo#...",
    "#ooooooo#..",
    "#oooooooo#.",
    "#ooooosss##",
    "#ooo#oo#...",
    "#oo##oo#...",
    "#s#.#soo#..",
    "##...#oo#..",
    ".....#so#..",
    "......##...",
    "...........",
];

/// The idle fill: the light gray of GT2's HUD arrows.
pub const FILL: [u8; 3] = [214, 214, 206];
const FILL_EDGE: [u8; 3] = [150, 150, 144];
/// The hover fill: GT2's orange menu ink (the color 128, 76, 46 modulating white).
pub const HOVER: [u8; 3] = [255, 152, 92];
const HOVER_EDGE: [u8; 3] = [200, 96, 46];

/// One cursor in the sheet: texel rectangle (x, y, w, h) and the hot spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub rect: [f32; 4],
    pub hot: [f32; 2],
}

/// The sheet's RGBA texels (rows top to bottom), its size, and the idle and hover sprites.
pub fn sheet() -> (u32, u32, Vec<u8>, Sprite, Sprite) {
    let aw = ARROW.iter().map(|r| r.len()).max().unwrap_or(0);
    let w = 2 * aw + 1;
    let h = ARROW.len();
    let mut px = vec![0u8; w * h * 4];
    for (k, (fill, edge)) in [(FILL, FILL_EDGE), (HOVER, HOVER_EDGE)].into_iter().enumerate() {
        let x0 = k * (aw + 1);
        for (y, row) in ARROW.iter().enumerate() {
            for (x, c) in row.bytes().enumerate() {
                let rgb = match c {
                    b'#' => [0, 0, 0],
                    b'o' => fill,
                    b's' => edge,
                    _ => continue,
                };
                let i = (y * w + x0 + x) * 4;
                px[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    let sprite = |k: usize| Sprite {
        rect: [(k * (aw + 1)) as f32, 0.0, aw as f32, h as f32],
        hot: [0.0, 0.0],
    };
    (w as u32, h as u32, px, sprite(0), sprite(1))
}

#[cfg(test)]
mod tests;
