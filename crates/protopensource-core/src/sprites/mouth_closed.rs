//! Closed-mouth sprite (shown while the microphone level is below the talking threshold).

/// Closed mouth, 64x32 RGB888 sprite (`6,144` bytes when complete).
///
/// Paste the comma-separated hex bytes exported from LED Matrix Studio
/// (**C / C++ FastLED** format, e.g. `0x0B, 0x00, 0x0F, ...`) between the
/// square brackets. An empty slice renders as an all-black face.
pub static MOUTH_CLOSED: &[u8] = &[];
