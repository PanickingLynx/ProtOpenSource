//! Mouth sprites exported from LED Matrix Studio.
//!
//! Each sprite is a flat byte array of RGB888 triplets for one 64x32 panel,
//! ordered left-to-right, top-to-bottom: `[r0, g0, b0, r1, g1, b1, ...]`.
//! A complete sprite therefore holds `64 * 32 * 3 = 6,144` bytes. The left
//! panel shows the sprite as-is and the right panel shows it mirrored (see
//! [`crate::visor::draw_face`]).
//!
//! # Adding your own Protogen face
//!
//! 1. Draw a 64x32 image in [LED Matrix Studio](https://sourceforge.net/projects/led-matrix-studio/).
//! 2. Export it as **C / C++ FastLED** (any other export format will not work).
//! 3. Copy the comma-separated hex bytes of the exported array
//!    (`0x0B, 0x00, 0x0F, ...`) between the square brackets of the matching
//!    `&[]` in the corresponding sprite file, for example:
//!
//! ```ignore
//! pub static MOUTH_CLOSED: &[u8] = &[0x0B, 0x00, 0x0F, /* ... */];
//! ```
//!
//! Empty or short sprites are safe: any missing byte is drawn as `0` (black).

mod mouth_closed;
mod mouth_loud;
mod mouth_normal;
mod mouth_quiet;
mod mouth_yelling;

pub use mouth_closed::MOUTH_CLOSED;
pub use mouth_loud::MOUTH_LOUD;
pub use mouth_normal::MOUTH_NORMAL;
pub use mouth_quiet::MOUTH_QUIET;
pub use mouth_yelling::MOUTH_YELLING;

/// Number of bytes in a complete single-panel sprite (`64 * 32 * 3 = 6,144`).
pub const SPRITE_BYTES: usize = crate::constants::PANEL_WIDTH * crate::constants::PANEL_HEIGHT * 3;
