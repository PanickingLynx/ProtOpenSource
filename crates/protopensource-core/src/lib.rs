//! # protopensource-core
//!
//! Hardware-independent, `#![no_std]` core logic of the ProtOpenSource
//! Protogen Interactive Visor Base (Rust port of firmware V1.5).
//!
//! The crate contains everything that does not touch ESP32 peripherals, so it
//! can be unit-tested on the host:
//!
//! * [`constants`] — display geometry, pin assignments, timings, startup splash
//!   strings and microphone thresholds (1:1 with the V1.5 `src/main.cpp`).
//! * [`pxmatrix`] — [`pxmatrix::PxMatrixBuffer`], a 4-bitplane framebuffer
//!   that stores pixels pre-encoded in the exact serial shift-register order
//!   expected by two daisy-chained 64x32 HUB75 panels (PxMatrix-compatible).
//! * [`sprites`] — the five mouth sprites exported from LED Matrix Studio.
//! * [`visor`] — mouth sprite selection, mirrored face drawing and the
//!   `"ProtOS"` / `"V1.5"` startup splash.

#![no_std]
#![deny(missing_docs)]

pub mod constants;
pub mod pxmatrix;
pub mod sprites;
pub mod visor;
