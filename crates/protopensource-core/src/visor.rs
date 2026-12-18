//! Visor behaviour: mouth sprite selection, mirrored face drawing and startup splash.
//!
//! These functions are the hardware-independent equivalents of `speak()`,
//! `drawFace()` and the startup part of `setup()` from the V1.5 C++ firmware.
//! They only touch a [`PxMatrixBuffer`]; timing and ADC sampling live in the
//! firmware crate.

use embedded_graphics::{
    Drawable,
    mono_font::{MonoTextStyle, ascii::FONT_6X9},
    pixelcolor::{Rgb888, RgbColor},
    prelude::Point,
    text::{Baseline, Text},
};

use crate::{
    constants::{
        LOUD_THRESHOLD, LOWER_CURSOR, LOWER_STARTUP, NORMAL_THRESHOLD, PANEL_HEIGHT, PANEL_WIDTH,
        START_TALKING_THRESHOLD, UPPER_CURSOR, UPPER_STARTUP, YELLING_THRESHOLD,
    },
    pxmatrix::PxMatrixBuffer,
    sprites::{MOUTH_CLOSED, MOUTH_LOUD, MOUTH_NORMAL, MOUTH_QUIET, MOUTH_YELLING},
};

/// Colour of the upper startup line (`display.color565(0, 0, 255)`).
pub const BLUE: Rgb888 = Rgb888::BLUE;

/// Colour of the lower startup line (`display.color565(255, 255, 255)`).
pub const WHITE: Rgb888 = Rgb888::WHITE;

/// The five mouth states of the visor, from closed to yelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouthSprite {
    /// Mouth shut ([`MOUTH_CLOSED`]).
    Closed,
    /// Mouth opened a tiny bit ([`MOUTH_QUIET`]).
    Quiet,
    /// Mouth opened for normal speech ([`MOUTH_NORMAL`]).
    Normal,
    /// Mouth opened wide for loud speech ([`MOUTH_LOUD`]).
    Loud,
    /// Mouth fully opened ([`MOUTH_YELLING`]).
    Yelling,
}

impl MouthSprite {
    /// Returns the RGB888 sprite bytes associated with this mouth state.
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            MouthSprite::Closed => MOUTH_CLOSED,
            MouthSprite::Quiet => MOUTH_QUIET,
            MouthSprite::Normal => MOUTH_NORMAL,
            MouthSprite::Loud => MOUTH_LOUD,
            MouthSprite::Yelling => MOUTH_YELLING,
        }
    }
}

/// Chooses the mouth sprite for a raw microphone ADC reading.
///
/// # Intentional V1.5 parity
///
/// This reproduces the V1.5 `speak()` ladder **exactly**, including its
/// ascending order of `if / else if` checks:
///
/// ```text
/// if level > 2100      -> Quiet
/// else if level > 2200 -> Normal
/// else if level > 2300 -> Loud
/// else if level > 2400 -> Yelling
/// else                 -> Closed
/// ```
///
/// Because every level above 2200/2300/2400 is also above 2100, the
/// `Normal`, `Loud` and `Yelling` branches are unreachable with the default
/// thresholds: the original firmware only ever shows `Quiet` or `Closed`. The
/// behaviour is kept deliberately for 1:1 parity with the C++ firmware; reorder
/// the checks (highest threshold first) if you want all five mouth states.
pub fn select_mouth_sprite(microphone_level: i32) -> MouthSprite {
    if microphone_level > START_TALKING_THRESHOLD {
        MouthSprite::Quiet
    } else if microphone_level > NORMAL_THRESHOLD {
        MouthSprite::Normal
    } else if microphone_level > LOUD_THRESHOLD {
        MouthSprite::Loud
    } else if microphone_level > YELLING_THRESHOLD {
        MouthSprite::Yelling
    } else {
        MouthSprite::Closed
    }
}

/// Returns `pixels[index]`, or `0` (black) when the sprite is shorter than `index + 1`.
fn sprite_byte(pixels: &[u8], index: usize) -> u8 {
    pixels.get(index).copied().unwrap_or(0)
}

/// Draws a 64x32 RGB888 sprite on both panels, the right one mirrored (`drawFace()`).
///
/// * Panel 0 (left): sprite pixel `(x, y)` is drawn at `(x + x_offset, y + y_offset)`,
///   reading the sprite left-to-right, top-to-bottom.
/// * Panel 1 (right): the sprite index restarts at `0` and, for each row, `x`
///   runs from `63` down to `0`, drawing at `(x + 64, y + y_offset)`. The right
///   panel is therefore a horizontal mirror of the left one. As in V1.5,
///   `x_offset` is **not** applied to the right panel.
///
/// Sprites shorter than `6,144` bytes (including the empty default sprites)
/// are safe: missing bytes are treated as `0`, so those pixels become black.
/// Pixels pushed off-screen by the offsets are clipped.
pub fn draw_face(fb: &mut PxMatrixBuffer, x_offset: i32, y_offset: i32, pixels: &[u8]) {
    let width = PANEL_WIDTH as i32;
    let height = PANEL_HEIGHT as i32;

    // Draw the first panel, left to right, top to bottom.
    let mut index = 0usize;
    for y in 0..height {
        for x in 0..width {
            fb.draw_pixel_rgb888(
                x + x_offset,
                y + y_offset,
                sprite_byte(pixels, index),
                sprite_byte(pixels, index + 1),
                sprite_byte(pixels, index + 2),
            );
            index += 3;
        }
    }

    // Draw the second panel mirrored.
    index = 0;
    for y in 0..height {
        for x in (0..width).rev() {
            fb.draw_pixel_rgb888(
                x + width,
                y + y_offset,
                sprite_byte(pixels, index),
                sprite_byte(pixels, index + 1),
                sprite_byte(pixels, index + 2),
            );
            index += 3;
        }
    }
}

/// Clears `fb` and draws `"ProtOS"` in [`BLUE`] with its top-left corner at `(16, 0)`.
///
/// Mirrors `display.clearDisplay(); setTextColor(BLUE); setCursor(16, 0); print(UPPER_STARTUP)`,
/// using the `FONT_6X9` monospace font with [`Baseline::Top`] and a transparent background.
pub fn render_upper_startup(fb: &mut PxMatrixBuffer) {
    fb.clear();
    draw_startup_text(fb, UPPER_STARTUP, UPPER_CURSOR, BLUE);
}

/// Draws `"V1.5"` in [`WHITE`] with its top-left corner at `(26, 8)`, keeping existing pixels.
///
/// Mirrors `setTextColor(WHITE); setCursor(26, 8); print(LOWER_STARTUP)`; the
/// buffer is **not** cleared, so `"ProtOS"` stays visible.
pub fn render_lower_startup(fb: &mut PxMatrixBuffer) {
    draw_startup_text(fb, LOWER_STARTUP, LOWER_CURSOR, WHITE);
}

/// Draws `text` in `color` using `FONT_6X9` with its top-left corner at `cursor`.
fn draw_startup_text(fb: &mut PxMatrixBuffer, text: &str, cursor: (i32, i32), color: Rgb888) {
    let style = MonoTextStyle::new(&FONT_6X9, color);
    let Ok(_) =
        Text::with_baseline(text, Point::new(cursor.0, cursor.1), style, Baseline::Top).draw(fb);
}

#[cfg(test)]
mod tests {
    //! Unit tests for sprite selection, face drawing and the startup splash.

    use super::*;
    use crate::constants::{DISPLAY_HEIGHT, DISPLAY_WIDTH};
    use crate::sprites::SPRITE_BYTES;

    /// Calls `visit(x, y, rgb444)` for every non-black pixel of `fb` and returns how many there were.
    fn lit_pixels(fb: &PxMatrixBuffer, mut visit: impl FnMut(usize, usize, (u8, u8, u8))) -> usize {
        let mut count = 0;
        for y in 0..DISPLAY_HEIGHT {
            for x in 0..DISPLAY_WIDTH {
                let c = fb.get_pixel_rgb444(x, y);
                if c != (0, 0, 0) {
                    visit(x, y, c);
                    count += 1;
                }
            }
        }
        count
    }

    /// Deterministic 4-bit-exact test colour for sprite pixel `(x, y)` (never black).
    fn sprite_color(x: usize, y: usize) -> (u8, u8, u8) {
        let r = (x % 16) as u8;
        let g = (y % 16) as u8;
        let b = ((x / 16 + y / 16 * 4) % 15 + 1) as u8;
        (r << 4, g << 4, b << 4)
    }

    /// Builds a full 6,144-byte sprite from [`sprite_color`].
    fn full_sprite() -> [u8; SPRITE_BYTES] {
        let mut sprite = [0u8; SPRITE_BYTES];
        for y in 0..PANEL_HEIGHT {
            for x in 0..PANEL_WIDTH {
                let (r, g, b) = sprite_color(x, y);
                let i = (y * PANEL_WIDTH + x) * 3;
                sprite[i] = r;
                sprite[i + 1] = g;
                sprite[i + 2] = b;
            }
        }
        sprite
    }

    /// Converts an RGB888 triple to the 4-bit values stored in the framebuffer.
    fn q(c: (u8, u8, u8)) -> (u8, u8, u8) {
        (c.0 >> 4, c.1 >> 4, c.2 >> 4)
    }

    /// The ladder follows the V1.5 ascending `if / else if` order exactly.
    #[test]
    fn select_mouth_sprite_v15_parity() {
        assert_eq!(select_mouth_sprite(i32::MIN), MouthSprite::Closed);
        assert_eq!(select_mouth_sprite(0), MouthSprite::Closed);
        assert_eq!(select_mouth_sprite(2100), MouthSprite::Closed);
        assert_eq!(select_mouth_sprite(2101), MouthSprite::Quiet);
        assert_eq!(select_mouth_sprite(2201), MouthSprite::Quiet);
        assert_eq!(select_mouth_sprite(2301), MouthSprite::Quiet);
        assert_eq!(select_mouth_sprite(2401), MouthSprite::Quiet);
        assert_eq!(select_mouth_sprite(4095), MouthSprite::Quiet);
        assert_eq!(select_mouth_sprite(i32::MAX), MouthSprite::Quiet);
    }

    /// Each mouth state maps to its sprite static.
    #[test]
    fn mouth_sprite_as_bytes() {
        assert!(core::ptr::eq(MouthSprite::Closed.as_bytes(), MOUTH_CLOSED));
        assert!(core::ptr::eq(MouthSprite::Quiet.as_bytes(), MOUTH_QUIET));
        assert!(core::ptr::eq(MouthSprite::Normal.as_bytes(), MOUTH_NORMAL));
        assert!(core::ptr::eq(MouthSprite::Loud.as_bytes(), MOUTH_LOUD));
        assert!(core::ptr::eq(
            MouthSprite::Yelling.as_bytes(),
            MOUTH_YELLING
        ));
    }

    /// An empty sprite blanks the whole display instead of panicking.
    #[test]
    fn draw_face_empty_sprite_is_black() {
        let mut fb = PxMatrixBuffer::new();
        for x in 0..128 {
            for y in 0..32 {
                fb.draw_pixel_rgb888(x, y, 255, 255, 255);
            }
        }
        draw_face(&mut fb, 0, 0, &[]);
        assert_eq!(fb, PxMatrixBuffer::new());
    }

    /// Every built-in (empty) mouth sprite can be drawn safely.
    #[test]
    fn draw_face_builtin_sprites() {
        for mouth in [
            MouthSprite::Closed,
            MouthSprite::Quiet,
            MouthSprite::Normal,
            MouthSprite::Loud,
            MouthSprite::Yelling,
        ] {
            let mut fb = PxMatrixBuffer::new();
            draw_face(&mut fb, 0, 0, mouth.as_bytes());
            assert_eq!(fb, PxMatrixBuffer::new());
        }
    }

    /// A partial sprite (including a dangling incomplete triplet) defaults missing bytes to 0.
    #[test]
    fn draw_face_partial_sprite() {
        // Two full pixels plus a lone red byte for the third pixel.
        let sprite = [0xF0, 0x00, 0x00, 0x00, 0xF0, 0x00, 0x80];
        let mut fb = PxMatrixBuffer::new();
        draw_face(&mut fb, 0, 0, &sprite);
        assert_eq!(fb.get_pixel_rgb444(0, 0), (15, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(1, 0), (0, 15, 0));
        assert_eq!(fb.get_pixel_rgb444(2, 0), (8, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(127, 0), (15, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(126, 0), (0, 15, 0));
        assert_eq!(fb.get_pixel_rgb444(125, 0), (8, 0, 0));
        assert_eq!(lit_pixels(&fb, |_, _, _| {}), 6);
    }

    /// A full 6,144-byte sprite appears as-is on the left and mirrored on the right.
    #[test]
    fn draw_face_full_sprite_mirrored() {
        let sprite = full_sprite();
        let mut fb = PxMatrixBuffer::new();
        draw_face(&mut fb, 0, 0, &sprite);
        for y in 0..PANEL_HEIGHT {
            for x in 0..PANEL_WIDTH {
                let expected = q(sprite_color(x, y));
                assert_eq!(fb.get_pixel_rgb444(x, y), expected, "left ({x}, {y})");
                assert_eq!(
                    fb.get_pixel_rgb444(127 - x, y),
                    expected,
                    "right ({}, {y})",
                    127 - x
                );
            }
        }
    }

    /// Bytes beyond 6,144 are ignored.
    #[test]
    fn draw_face_ignores_extra_bytes() {
        let mut long = [0xFFu8; SPRITE_BYTES + 30];
        long[..SPRITE_BYTES].copy_from_slice(&full_sprite());
        let mut a = PxMatrixBuffer::new();
        let mut b = PxMatrixBuffer::new();
        draw_face(&mut a, 0, 0, &long);
        draw_face(&mut b, 0, 0, &full_sprite());
        assert_eq!(a, b);
    }

    /// `x_offset` shifts only the left panel; `y_offset` shifts both, with clipping.
    #[test]
    fn draw_face_offsets() {
        let sprite = full_sprite();
        let mut fb = PxMatrixBuffer::new();
        draw_face(&mut fb, 0, 3, &sprite);
        // Rows pushed below y = 31 are clipped; row 0..3 untouched (black).
        assert_eq!(fb.get_pixel_rgb444(0, 2), (0, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(5, 3), q(sprite_color(5, 0)));
        assert_eq!(fb.get_pixel_rgb444(127 - 5, 3), q(sprite_color(5, 0)));

        let mut fb = PxMatrixBuffer::new();
        draw_face(&mut fb, 2, 0, &sprite);
        // Left panel shifted right by 2; its last columns spill into the right panel
        // but are overwritten by the right panel, which ignores x_offset.
        assert_eq!(fb.get_pixel_rgb444(0, 0), (0, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(2, 0), q(sprite_color(0, 0)));
        assert_eq!(fb.get_pixel_rgb444(64, 0), q(sprite_color(63, 0)));
        assert_eq!(fb.get_pixel_rgb444(127, 0), q(sprite_color(0, 0)));
    }

    /// `render_upper_startup` clears the buffer and draws blue "ProtOS" inside its text box.
    #[test]
    fn upper_startup_rendering() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(120, 30, 255, 0, 0);
        render_upper_startup(&mut fb);
        assert_eq!(
            fb.get_pixel_rgb444(120, 30),
            (0, 0, 0),
            "buffer must be cleared"
        );

        // "ProtOS" = 6 glyphs x 6 px wide, 9 px tall, top-left at (16, 0).
        let (x0, y0) = (16usize, 0usize);
        let (x1, y1) = (x0 + 6 * 6, y0 + 9);
        let count = lit_pixels(&fb, |x, y, c| {
            assert!(
                (x0..x1).contains(&x) && (y0..y1).contains(&y),
                "pixel ({x}, {y}) outside box"
            );
            assert_eq!(c, (0, 0, 15), "pixel ({x}, {y}) must be blue");
        });
        assert!(count > 30, "expected glyph pixels, got {count}");
        // First glyph 'P' starts at the cursor column.
        assert!((0..9).any(|y| fb.get_pixel_rgb444(x0 + 1, y) != (0, 0, 0)));
    }

    /// `render_lower_startup` adds white "V1.5" at (26, 8) without erasing "ProtOS".
    #[test]
    fn lower_startup_rendering() {
        let mut upper_only = PxMatrixBuffer::new();
        render_upper_startup(&mut upper_only);
        let mut fb = upper_only;
        render_lower_startup(&mut fb);

        // "V1.5" = 4 glyphs x 6 px wide, 9 px tall, top-left at (26, 8).
        let (x0, y0) = (26usize, 8usize);
        let (x1, y1) = (x0 + 4 * 6, y0 + 9);
        let mut white = 0;
        lit_pixels(&fb, |x, y, c| {
            if c == (15, 15, 15) {
                white += 1;
                assert!(
                    (x0..x1).contains(&x) && (y0..y1).contains(&y),
                    "white ({x}, {y}) outside box"
                );
            } else {
                assert_eq!(c, (0, 0, 15), "non-white pixel ({x}, {y}) must be blue");
                assert_eq!(upper_only.get_pixel_rgb444(x, y), c);
            }
        });
        assert!(white > 15, "expected glyph pixels, got {white}");
        // Every blue "ProtOS" pixel that is not overdrawn by "V1.5" survives.
        lit_pixels(&upper_only, |x, y, c| {
            let now = fb.get_pixel_rgb444(x, y);
            assert!(
                now == c || now == (15, 15, 15),
                "ProtOS pixel ({x}, {y}) was erased"
            );
        });
    }

    /// The splash colours match `color565(0, 0, 255)` and `color565(255, 255, 255)`.
    #[test]
    fn startup_colors() {
        assert_eq!((BLUE.r(), BLUE.g(), BLUE.b()), (0, 0, 255));
        assert_eq!((WHITE.r(), WHITE.g(), WHITE.b()), (255, 255, 255));
    }
}
