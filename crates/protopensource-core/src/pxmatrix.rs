//! PxMatrix-compatible, pre-encoded framebuffer for two daisy-chained 64x32 HUB75 panels.
//!
//! The original V1.5 firmware used the Arduino `PxMatrix` library with
//! `PxMATRIX display(128, 32, ...)`, `display.begin(16)` (1/16 scan),
//! `display.setPanelsWidth(2)` and a 4-bit colour depth. `PxMatrix` keeps its
//! framebuffer in exactly the byte order that is shifted out over SPI, so a
//! refresh only has to stream bytes. [`PxMatrixBuffer`] reproduces that layout.
//!
//! # Shift-register layout
//!
//! The panel data lines are wired as one long serial chain
//! `MOSI -> R1 -> R2 -> G1 -> G2 -> B1 -> B2` across both panels and clocked
//! with `SPI_MODE0`, `MSBFIRST`. Because the first bit shifted in ends up at
//! the far end of the chain, the 96 bytes of one scan row `r` of one bitplane
//! are ordered as:
//!
//! | Bytes      | Line | Display row  |
//! |------------|------|--------------|
//! | `0..16`    | `B2` | `y = r + 16` |
//! | `16..32`   | `B1` | `y = r`      |
//! | `32..48`   | `G2` | `y = r + 16` |
//! | `48..64`   | `G1` | `y = r`      |
//! | `64..80`   | `R2` | `y = r + 16` |
//! | `80..96`   | `R1` | `y = r`      |
//!
//! Inside each 16-byte slice, column `x` (`0..128`) lives in byte
//! `15 - (x / 8)` at bit mask `1 << (x % 8)`.
//!
//! # Colour depth
//!
//! Incoming 8-bit channels are quantised to 4 bits (`c >> 4`). Bit `p` of the
//! 4-bit value is stored in bitplane `p`; bitplane `p` is displayed for
//! [`PxMatrixBuffer::plane_show_time_us`] microseconds (binary-coded modulation).

use core::convert::Infallible;

use embedded_graphics_core::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::{Rgb888, RgbColor},
};

use crate::constants::{COLOR_DEPTH, DISPLAY_HEIGHT, DISPLAY_WIDTH, ROW_SHIFT_BYTES, SCAN_ROWS};

/// Number of bytes occupied by one colour line (`128` columns / `8` bits).
const CHANNEL_BYTES: usize = DISPLAY_WIDTH / 8;

/// Byte offset of the `B2` slice (blue, lower half `y = r + 16`) within a 96-byte row.
const B2_OFFSET: usize = 0;

/// Byte offset of the `B1` slice (blue, upper half `y = r`) within a 96-byte row.
const B1_OFFSET: usize = 16;

/// Byte offset of the `G2` slice (green, lower half `y = r + 16`) within a 96-byte row.
const G2_OFFSET: usize = 32;

/// Byte offset of the `G1` slice (green, upper half `y = r`) within a 96-byte row.
const G1_OFFSET: usize = 48;

/// Byte offset of the `R2` slice (red, lower half `y = r + 16`) within a 96-byte row.
const R2_OFFSET: usize = 64;

/// Byte offset of the `R1` slice (red, upper half `y = r`) within a 96-byte row.
const R1_OFFSET: usize = 80;

/// Location of one pixel inside a 96-byte shift row, for all three colour lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PixelLocation {
    /// Multiplexed scan row (`0..16`) that holds the pixel.
    row: usize,
    /// Byte index (`0..96`) of the red bit inside the shift row.
    red_byte: usize,
    /// Byte index (`0..96`) of the green bit inside the shift row.
    green_byte: usize,
    /// Byte index (`0..96`) of the blue bit inside the shift row.
    blue_byte: usize,
    /// Bit mask selecting the pixel's column within each of the three bytes.
    mask: u8,
}

impl PixelLocation {
    /// Computes the shift-row location of in-bounds pixel `(x, y)`.
    ///
    /// Callers must guarantee `x < DISPLAY_WIDTH` and `y < DISPLAY_HEIGHT`.
    const fn new(x: usize, y: usize) -> Self {
        let upper_half = y < SCAN_ROWS;
        let row = y % SCAN_ROWS;
        let byte_in_channel = (CHANNEL_BYTES - 1) - (x / 8);
        let (r_off, g_off, b_off) = if upper_half {
            (R1_OFFSET, G1_OFFSET, B1_OFFSET)
        } else {
            (R2_OFFSET, G2_OFFSET, B2_OFFSET)
        };
        Self {
            row,
            red_byte: r_off + byte_in_channel,
            green_byte: g_off + byte_in_channel,
            blue_byte: b_off + byte_in_channel,
            mask: 1u8 << (x % 8),
        }
    }
}

/// Framebuffer holding the visor image pre-encoded as PxMatrix shift-register bytes.
///
/// Layout: `[bitplane (0..4)][scan row (0..16)][shift byte (0..96)]`, i.e.
/// `4 x 16 x 96 = 6,144` bytes. The type is `Copy` so a consumer can cheaply
/// snapshot it, and [`PxMatrixBuffer::new`] is `const` so it can initialise a
/// `static`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxMatrixBuffer {
    /// Bitplane-major shift data: `planes[plane][row]` is the 96-byte SPI payload.
    planes: [[[u8; ROW_SHIFT_BYTES]; SCAN_ROWS]; COLOR_DEPTH],
}

impl Default for PxMatrixBuffer {
    /// Returns an all-black framebuffer (same as [`PxMatrixBuffer::new`]).
    fn default() -> Self {
        Self::new()
    }
}

impl PxMatrixBuffer {
    /// Creates an all-black framebuffer.
    pub const fn new() -> Self {
        Self {
            planes: [[[0u8; ROW_SHIFT_BYTES]; SCAN_ROWS]; COLOR_DEPTH],
        }
    }

    /// Turns every pixel black (`display.clearDisplay()`).
    pub fn clear(&mut self) {
        self.planes = [[[0u8; ROW_SHIFT_BYTES]; SCAN_ROWS]; COLOR_DEPTH];
    }

    /// Sets pixel `(x, y)` to the 8-bit-per-channel colour `(r, g, b)`
    /// (`display.drawPixelRGB888`).
    ///
    /// Each channel is quantised to 4 bits (`c >> 4`). Coordinates outside
    /// `0..128 x 0..32` are silently clipped.
    pub fn draw_pixel_rgb888(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8) {
        if x < 0 || y < 0 || x >= DISPLAY_WIDTH as i32 || y >= DISPLAY_HEIGHT as i32 {
            return;
        }
        let loc = PixelLocation::new(x as usize, y as usize);
        let (r4, g4, b4) = (r >> 4, g >> 4, b >> 4);
        for (plane, rows) in self.planes.iter_mut().enumerate() {
            let row = &mut rows[loc.row];
            Self::write_bit(row, loc.red_byte, loc.mask, (r4 >> plane) & 1 != 0);
            Self::write_bit(row, loc.green_byte, loc.mask, (g4 >> plane) & 1 != 0);
            Self::write_bit(row, loc.blue_byte, loc.mask, (b4 >> plane) & 1 != 0);
        }
    }

    /// Reads back pixel `(x, y)` as 4-bit-per-channel `(r, g, b)` values (`0..=15`).
    ///
    /// Coordinates outside `0..128 x 0..32` return `(0, 0, 0)`.
    pub fn get_pixel_rgb444(&self, x: usize, y: usize) -> (u8, u8, u8) {
        if x >= DISPLAY_WIDTH || y >= DISPLAY_HEIGHT {
            return (0, 0, 0);
        }
        let loc = PixelLocation::new(x, y);
        let (mut r, mut g, mut b) = (0u8, 0u8, 0u8);
        for (plane, rows) in self.planes.iter().enumerate() {
            let row = &rows[loc.row];
            r |= Self::read_bit(row, loc.red_byte, loc.mask) << plane;
            g |= Self::read_bit(row, loc.green_byte, loc.mask) << plane;
            b |= Self::read_bit(row, loc.blue_byte, loc.mask) << plane;
        }
        (r, g, b)
    }

    /// Returns the 96-byte SPI payload of scan row `row` in bitplane `plane`.
    ///
    /// # Panics
    ///
    /// Panics if `plane >= COLOR_DEPTH` or `row >= SCAN_ROWS`.
    pub fn row_plane_bytes(&self, plane: usize, row: usize) -> &[u8; ROW_SHIFT_BYTES] {
        &self.planes[plane][row]
    }

    /// Packs an RGB888 colour into RGB565 (`display.color565`, Adafruit GFX semantics).
    pub const fn color565(r: u8, g: u8, b: u8) -> u16 {
        (((r as u16) & 0xF8) << 8) | (((g as u16) & 0xFC) << 3) | ((b as u16) >> 3)
    }

    /// Expands an RGB565 colour to RGB888 exactly like `PxMatrix::drawPixelRGB565`.
    ///
    /// Uses PxMatrix's rounding scale factors so `0xFFFF` maps to `(255, 255, 255)`.
    pub const fn rgb565_to_rgb888(color: u16) -> (u8, u8, u8) {
        let r5 = ((color >> 11) & 0x1F) as u32;
        let g6 = ((color >> 5) & 0x3F) as u32;
        let b5 = (color & 0x1F) as u32;
        let r = ((r5 * 527 + 23) >> 6) as u8;
        let g = ((g6 * 259 + 33) >> 6) as u8;
        let b = ((b5 * 527 + 23) >> 6) as u8;
        (r, g, b)
    }

    /// Returns the `OE` on-time in microseconds for bitplane `plane`.
    ///
    /// Matches PxMatrix's `latch_time = (show_time * (1 << plane) * brightness) / 255 / 2`
    /// at the default brightness of `255`, i.e. `(base_show_time_us << plane) / 2`.
    /// Returns `0` for `plane >= COLOR_DEPTH`.
    pub const fn plane_show_time_us(base_show_time_us: u32, plane: usize) -> u32 {
        if plane >= COLOR_DEPTH {
            return 0;
        }
        (base_show_time_us << plane) / 2
    }

    /// Sets (`on == true`) or clears the bits selected by `mask` in `row[byte]`.
    fn write_bit(row: &mut [u8; ROW_SHIFT_BYTES], byte: usize, mask: u8, on: bool) {
        if on {
            row[byte] |= mask;
        } else {
            row[byte] &= !mask;
        }
    }

    /// Returns `1` if the bit selected by `mask` is set in `row[byte]`, else `0`.
    fn read_bit(row: &[u8; ROW_SHIFT_BYTES], byte: usize, mask: u8) -> u8 {
        u8::from(row[byte] & mask != 0)
    }
}

impl OriginDimensions for PxMatrixBuffer {
    /// Returns the display size, `128 x 32` pixels.
    fn size(&self) -> Size {
        Size::new(DISPLAY_WIDTH as u32, DISPLAY_HEIGHT as u32)
    }
}

impl DrawTarget for PxMatrixBuffer {
    /// Colours are accepted as 24-bit RGB888 and quantised to 4 bits per channel.
    type Color = Rgb888;
    /// Drawing into RAM cannot fail.
    type Error = Infallible;

    /// Draws every pixel via [`PxMatrixBuffer::draw_pixel_rgb888`], clipping out-of-bounds points.
    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            self.draw_pixel_rgb888(point.x, point.y, color.r(), color.g(), color.b());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for the shift-register encoding of [`PxMatrixBuffer`].

    use super::*;
    use embedded_graphics_core::geometry::Point;

    /// Columns exercised by the mapping tests (byte and panel boundaries).
    const TEST_COLUMNS: [usize; 8] = [0, 1, 7, 8, 63, 64, 120, 127];

    /// Colour line under test: which RGB channel and which panel half.
    #[derive(Debug, Clone, Copy)]
    enum Line {
        /// Red, upper half (`y = r`).
        R1,
        /// Red, lower half (`y = r + 16`).
        R2,
        /// Green, upper half (`y = r`).
        G1,
        /// Green, lower half (`y = r + 16`).
        G2,
        /// Blue, upper half (`y = r`).
        B1,
        /// Blue, lower half (`y = r + 16`).
        B2,
    }

    impl Line {
        /// All six colour lines.
        const ALL: [Line; 6] = [Line::R1, Line::R2, Line::G1, Line::G2, Line::B1, Line::B2];

        /// Expected byte offset of this line's 16-byte slice inside a shift row.
        fn offset(self) -> usize {
            match self {
                Line::B2 => 0,
                Line::B1 => 16,
                Line::G2 => 32,
                Line::G1 => 48,
                Line::R2 => 64,
                Line::R1 => 80,
            }
        }

        /// Whether the line drives the lower half of the display (`y >= 16`).
        fn lower(self) -> bool {
            matches!(self, Line::R2 | Line::G2 | Line::B2)
        }

        /// RGB888 colour whose 4-bit quantisation on this line's channel is `value4`.
        fn color(self, value4: u8) -> (u8, u8, u8) {
            let c = value4 << 4;
            match self {
                Line::R1 | Line::R2 => (c, 0, 0),
                Line::G1 | Line::G2 => (0, c, 0),
                Line::B1 | Line::B2 => (0, 0, c),
            }
        }
    }

    /// Returns the `(plane, row, byte, mask)` of every set bit in `fb`.
    fn set_bits(fb: &PxMatrixBuffer) -> impl Iterator<Item = (usize, usize, usize, u8)> + '_ {
        (0..COLOR_DEPTH).flat_map(move |plane| {
            (0..SCAN_ROWS).flat_map(move |row| {
                (0..ROW_SHIFT_BYTES).flat_map(move |byte| {
                    let value = fb.row_plane_bytes(plane, row)[byte];
                    (0..8)
                        .map(|bit| 1u8 << bit)
                        .filter(move |mask| value & mask != 0)
                        .map(move |mask| (plane, row, byte, mask))
                })
            })
        })
    }

    /// Counts the set bits across all bitplanes of `fb`.
    fn count_set_bits(fb: &PxMatrixBuffer) -> usize {
        set_bits(fb).count()
    }

    /// The buffer is exactly 4 x 16 x 96 = 6,144 bytes and starts black.
    #[test]
    fn new_buffer_is_6144_bytes_and_black() {
        assert_eq!(core::mem::size_of::<PxMatrixBuffer>(), 6_144);
        let fb = PxMatrixBuffer::new();
        assert_eq!(count_set_bits(&fb), 0);
        assert_eq!(fb, PxMatrixBuffer::default());
    }

    /// `new()` is usable in a `static` initialiser.
    #[test]
    fn new_is_const() {
        /// Statically initialised framebuffer.
        static FB: PxMatrixBuffer = PxMatrixBuffer::new();
        assert_eq!(count_set_bits(&FB), 0);
    }

    /// Every colour line and bitplane maps each column to the documented byte and bit.
    #[test]
    fn shift_mapping_all_lines_and_planes() {
        for line in Line::ALL {
            for plane in 0..COLOR_DEPTH {
                for &x in &TEST_COLUMNS {
                    for scan_row in [0usize, 5, 15] {
                        let y = if line.lower() {
                            scan_row + 16
                        } else {
                            scan_row
                        };
                        let (r, g, b) = line.color(1 << plane);
                        let mut fb = PxMatrixBuffer::new();
                        fb.draw_pixel_rgb888(x as i32, y as i32, r, g, b);

                        let expected_byte = line.offset() + 15 - x / 8;
                        let expected_mask = 1u8 << (x % 8);
                        let mut bits = set_bits(&fb);
                        let only = bits.next().expect("one bit must be set");
                        assert!(bits.next().is_none(), "exactly one bit must be set");
                        assert_eq!(
                            only,
                            (plane, scan_row, expected_byte, expected_mask),
                            "line {line:?} plane {plane} x {x} y {y}"
                        );
                    }
                }
            }
        }
    }

    /// Spot checks of the column-to-byte mapping at the extremes of the chain.
    #[test]
    fn column_byte_and_mask_extremes() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(0, 0, 0xFF, 0, 0);
        assert_eq!(fb.row_plane_bytes(0, 0)[80 + 15], 0x01);
        fb.draw_pixel_rgb888(127, 0, 0xFF, 0, 0);
        assert_eq!(fb.row_plane_bytes(3, 0)[80], 0x80);
        fb.draw_pixel_rgb888(8, 31, 0, 0, 0xFF);
        assert_eq!(fb.row_plane_bytes(2, 15)[14], 0x01);
    }

    /// Full white sets the pixel bit on all three lines in all four planes.
    #[test]
    fn white_sets_twelve_bits() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(42, 20, 255, 255, 255);
        assert_eq!(count_set_bits(&fb), 3 * COLOR_DEPTH);
        assert_eq!(fb.get_pixel_rgb444(42, 20), (15, 15, 15));
    }

    /// 8-bit channels are quantised with `>> 4`.
    #[test]
    fn quantisation_is_high_nibble() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(3, 3, 0x0F, 0x10, 0xA7);
        assert_eq!(fb.get_pixel_rgb444(3, 3), (0, 1, 0xA));
    }

    /// Every pixel round-trips through draw/get with a distinct 4-bit colour.
    #[test]
    fn round_trip_all_pixels() {
        let mut fb = PxMatrixBuffer::new();
        let color = |x: usize, y: usize| {
            (
                ((x + y) % 16) as u8,
                ((x * 3 + y) % 16) as u8,
                ((x + y * 7) % 16) as u8,
            )
        };
        for y in 0..DISPLAY_HEIGHT {
            for x in 0..DISPLAY_WIDTH {
                let (r, g, b) = color(x, y);
                fb.draw_pixel_rgb888(x as i32, y as i32, r << 4, g << 4, b << 4);
            }
        }
        for y in 0..DISPLAY_HEIGHT {
            for x in 0..DISPLAY_WIDTH {
                assert_eq!(fb.get_pixel_rgb444(x, y), color(x, y), "pixel ({x}, {y})");
            }
        }
    }

    /// Redrawing a pixel darker clears the previously set bits.
    #[test]
    fn overwrite_clears_bits() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(10, 10, 255, 255, 255);
        fb.draw_pixel_rgb888(10, 10, 0x50, 0, 0);
        assert_eq!(fb.get_pixel_rgb444(10, 10), (5, 0, 0));
        fb.draw_pixel_rgb888(10, 10, 0, 0, 0);
        assert_eq!(count_set_bits(&fb), 0);
    }

    /// Neighbouring pixels sharing a byte do not disturb each other.
    #[test]
    fn neighbours_are_independent() {
        let mut fb = PxMatrixBuffer::new();
        fb.draw_pixel_rgb888(16, 4, 255, 0, 0);
        fb.draw_pixel_rgb888(17, 4, 0, 255, 0);
        fb.draw_pixel_rgb888(16, 20, 0, 0, 255);
        assert_eq!(fb.get_pixel_rgb444(16, 4), (15, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(17, 4), (0, 15, 0));
        assert_eq!(fb.get_pixel_rgb444(16, 20), (0, 0, 15));
        fb.draw_pixel_rgb888(16, 4, 0, 0, 0);
        assert_eq!(fb.get_pixel_rgb444(17, 4), (0, 15, 0));
        assert_eq!(fb.get_pixel_rgb444(16, 20), (0, 0, 15));
    }

    /// Out-of-bounds writes are clipped and out-of-bounds reads return black.
    #[test]
    fn out_of_bounds_is_clipped() {
        let mut fb = PxMatrixBuffer::new();
        for (x, y) in [
            (-1, 0),
            (0, -1),
            (128, 0),
            (0, 32),
            (i32::MIN, i32::MAX),
            (500, 500),
        ] {
            fb.draw_pixel_rgb888(x, y, 255, 255, 255);
        }
        assert_eq!(count_set_bits(&fb), 0);
        assert_eq!(fb.get_pixel_rgb444(128, 0), (0, 0, 0));
        assert_eq!(fb.get_pixel_rgb444(0, 32), (0, 0, 0));
    }

    /// `clear()` blacks out a populated buffer.
    #[test]
    fn clear_resets_all_bits() {
        let mut fb = PxMatrixBuffer::new();
        for x in 0..128 {
            fb.draw_pixel_rgb888(x, x % 32, 255, 128, 64);
        }
        assert!(count_set_bits(&fb) > 0);
        fb.clear();
        assert_eq!(count_set_bits(&fb), 0);
    }

    /// `color565` matches Adafruit GFX packing for primary colours.
    #[test]
    fn color565_packing() {
        assert_eq!(PxMatrixBuffer::color565(255, 0, 0), 0xF800);
        assert_eq!(PxMatrixBuffer::color565(0, 255, 0), 0x07E0);
        assert_eq!(PxMatrixBuffer::color565(0, 0, 255), 0x001F);
        assert_eq!(PxMatrixBuffer::color565(255, 255, 255), 0xFFFF);
        assert_eq!(PxMatrixBuffer::color565(0, 0, 0), 0x0000);
        assert_eq!(PxMatrixBuffer::color565(0x12, 0x34, 0x56), 0x11AA);
    }

    /// `rgb565_to_rgb888` matches PxMatrix's rounding expansion.
    #[test]
    fn rgb565_expansion() {
        assert_eq!(PxMatrixBuffer::rgb565_to_rgb888(0xFFFF), (255, 255, 255));
        assert_eq!(PxMatrixBuffer::rgb565_to_rgb888(0x0000), (0, 0, 0));
        assert_eq!(PxMatrixBuffer::rgb565_to_rgb888(0xF800), (255, 0, 0));
        assert_eq!(PxMatrixBuffer::rgb565_to_rgb888(0x07E0), (0, 255, 0));
        assert_eq!(PxMatrixBuffer::rgb565_to_rgb888(0x001F), (0, 0, 255));
        // Round trip preserves the 4-bit quantised value for every 4-bit level.
        for v in 0..16u8 {
            let c = v << 4 | v;
            let (r, g, b) = PxMatrixBuffer::rgb565_to_rgb888(PxMatrixBuffer::color565(c, c, c));
            assert_eq!((r >> 4, g >> 4, b >> 4), (v, v, v));
        }
    }

    /// Bitplane show times follow `(base << plane) / 2` and are zero past the colour depth.
    #[test]
    fn plane_show_times() {
        let times: [u32; 5] = core::array::from_fn(|p| {
            PxMatrixBuffer::plane_show_time_us(DISPLAY_SHOW_TIME_US_TEST, p)
        });
        assert_eq!(times, [25, 50, 100, 200, 0]);
        assert_eq!(PxMatrixBuffer::plane_show_time_us(50, usize::MAX), 0);
    }

    /// Base show time used by [`plane_show_times`] (mirrors `display.display(50)`).
    const DISPLAY_SHOW_TIME_US_TEST: u32 = crate::constants::DISPLAY_SHOW_TIME_US;

    /// The `embedded-graphics` `DrawTarget` impl reports 128x32 and clips.
    #[test]
    fn draw_target_integration() {
        let mut fb = PxMatrixBuffer::new();
        assert_eq!(fb.size(), Size::new(128, 32));
        let pixels = [
            Pixel(Point::new(5, 6), Rgb888::new(0xF0, 0x80, 0x10)),
            Pixel(Point::new(-5, 6), Rgb888::WHITE),
            Pixel(Point::new(5, 99), Rgb888::WHITE),
        ];
        let Ok(()) = fb.draw_iter(pixels);
        assert_eq!(fb.get_pixel_rgb444(5, 6), (15, 8, 1));
        assert_eq!(count_set_bits(&fb), 4 + 1 + 1);
    }

    /// `row_plane_bytes` returns the stored row for every plane/row index.
    #[test]
    fn row_plane_bytes_covers_all_indices() {
        let fb = PxMatrixBuffer::new();
        for plane in 0..COLOR_DEPTH {
            for row in 0..SCAN_ROWS {
                assert_eq!(fb.row_plane_bytes(plane, row), &[0u8; ROW_SHIFT_BYTES]);
            }
        }
    }

    /// `row_plane_bytes` panics on an out-of-range bitplane.
    #[test]
    #[should_panic]
    fn row_plane_bytes_panics_out_of_range() {
        let fb = PxMatrixBuffer::new();
        let _ = fb.row_plane_bytes(COLOR_DEPTH, 0);
    }
}
