//! Compile-time constants shared by the core logic and the ESP32 firmware.
//!
//! Every value mirrors the V1.5 C++ firmware (`src/main.cpp`) and the wiring
//! guide in `doc/ESP32-TO-P3MATRIX.pdf`, so the Rust port behaves 1:1 with the
//! original PlatformIO / PxMatrix project.

// ---------------------------------------------------------------------------
// Display & scan geometry
// ---------------------------------------------------------------------------

/// Total width of the visor display in pixels (two 64x32 panels side by side).
pub const DISPLAY_WIDTH: usize = 128;

/// Total height of the visor display in pixels.
pub const DISPLAY_HEIGHT: usize = 32;

/// Width of a single HUB75 P3 LED matrix panel in pixels.
pub const PANEL_WIDTH: usize = 64;

/// Height of a single HUB75 P3 LED matrix panel in pixels.
pub const PANEL_HEIGHT: usize = 32;

/// Number of panels daisy-chained horizontally (`display.setPanelsWidth(2)`).
pub const PANELS_WIDTH: usize = 2;

/// Number of multiplexed scan rows (`display.begin(16)`, 1/16 scan).
///
/// Each scan row `r` lights display row `r` (upper half, `R1/G1/B1`) and
/// display row `r + 16` (lower half, `R2/G2/B2`) at the same time.
pub const SCAN_ROWS: usize = 16;

/// Number of binary-coded-modulation bitplanes per colour channel (4-bit colour).
pub const COLOR_DEPTH: usize = 4;

/// Number of bytes shifted out over SPI for one scan row of one bitplane.
///
/// `6` colour lines (`R1, R2, G1, G2, B1, B2`) x `128` columns / `8` bits = `96`.
pub const ROW_SHIFT_BYTES: usize = 96;

// ---------------------------------------------------------------------------
// Pin assignments (ESP32 GPIO numbers)
// ---------------------------------------------------------------------------

/// GPIO of the MAX4466 microphone output (ADC2 channel on GPIO12).
pub const MIC_PIN: u8 = 12;

/// GPIO driving the HUB75 latch (`LAT` / `STB`) line.
pub const P_LAT: u8 = 22;

/// GPIO driving HUB75 row address line `A`.
pub const P_A: u8 = 19;

/// GPIO driving HUB75 row address line `B`.
pub const P_B: u8 = 23;

/// GPIO driving HUB75 row address line `C`.
pub const P_C: u8 = 18;

/// GPIO driving HUB75 row address line `D`.
pub const P_D: u8 = 5;

/// GPIO driving HUB75 row address line `E`.
pub const P_E: u8 = 15;

/// GPIO driving the HUB75 output-enable (`OE`, active low) line.
pub const P_OE: u8 = 16;

/// GPIO used as SPI MOSI (HSPI default), feeding the panel colour data input.
pub const P_SPI_MOSI: u8 = 13;

/// GPIO used as SPI clock (HSPI default), feeding the panel `CLK` input.
pub const P_SPI_CLK: u8 = 14;

// ---------------------------------------------------------------------------
// Timing & SPI
// ---------------------------------------------------------------------------

/// SPI clock frequency for shifting pixel data (`#define PxMATRIX_SPI_FREQUENCY 19000000`).
pub const PXMATRIX_SPI_FREQUENCY_HZ: u32 = 19_000_000;

/// Settling delay in microseconds after changing a row address line
/// (`display.setMuxDelay(2, 2, 2, 2, 2)`).
pub const MUX_DELAY_US: u32 = 2;

/// Base `OE` on-time in microseconds per scan row (`display.display(50)`).
pub const DISPLAY_SHOW_TIME_US: u32 = 50;

/// Delay in milliseconds between two refresh cycles on the display core (`delay(1)`).
pub const REFRESH_DELAY_MS: u32 = 1;

/// Time in milliseconds a selected mouth sprite is held by `speak()`.
pub const SPEAK_HOLD_MS: u32 = 100;

/// Time in milliseconds the upper startup line is shown alone (`waitInterruptable(1000)`).
pub const UPPER_STARTUP_WAIT_MS: u32 = 1000;

/// Time in milliseconds the full startup splash is shown (`waitInterruptable(3000)`).
pub const LOWER_STARTUP_WAIT_MS: u32 = 3000;

// ---------------------------------------------------------------------------
// Startup splash
// ---------------------------------------------------------------------------

/// Upper startup splash text (`#define UPPER_STARTUP "ProtOS"`).
pub const UPPER_STARTUP: &str = "ProtOS";

/// Lower startup splash text (`#define LOWER_STARTUP "V1.5"`).
pub const LOWER_STARTUP: &str = "V1.5";

/// Top-left text cursor `(x, y)` of the upper startup line (`display.setCursor(16, 0)`).
pub const UPPER_CURSOR: (i32, i32) = (16, 0);

/// Top-left text cursor `(x, y)` of the lower startup line (`display.setCursor(26, 8)`).
pub const LOWER_CURSOR: (i32, i32) = (26, 8);

// ---------------------------------------------------------------------------
// Microphone thresholds (raw 12-bit ADC readings)
// ---------------------------------------------------------------------------

/// ADC level above which the visor starts "talking" (`start_talking_threshhold`).
///
/// Tune these values for your microphone placement, visor, fan and voice.
pub const START_TALKING_THRESHOLD: i32 = 2100;

/// ADC level for normal speech (`normal_threshhold`).
pub const NORMAL_THRESHOLD: i32 = 2200;

/// ADC level for loud speech (`loud_threshhold`).
pub const LOUD_THRESHOLD: i32 = 2300;

/// ADC level for yelling (`yelling_threshhold`).
pub const YELLING_THRESHOLD: i32 = 2400;
