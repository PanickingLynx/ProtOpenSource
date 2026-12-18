//! PxMatrix-compatible HUB75 refresh driver for two chained 64x32 panels.
//!
//! This module is a 1:1 port of the parts of the Arduino `PxMatrix` library
//! that the V1.5 C++ firmware relied on:
//!
//! * `PxMATRIX display(128, 32, P_LAT, P_OE, P_A, P_B, P_C, P_D, P_E)`
//! * `display.begin(16)` (1/16 scan, so `P_E` is held `Low`)
//! * `display.setMuxDelay(2, 2, 2, 2, 2)` (2 µs settle time after every
//!   address line write)
//! * `display.setFastUpdate(false)` (blank, select row, shift, latch, then
//!   light the row for the plane's show time)
//! * `display.display(50)` called from a dedicated core every 1 ms
//!
//! The pixel data lives in the shared [`FRAMEBUFFER`], which stores the
//! bit-planes already encoded in the panel's `RRGGBB` shift order (see
//! [`protopensource_core::pxmatrix`]). The refresh loop copies one 96-byte row
//! out of it inside a very short critical section, then shifts that private
//! copy out over SPI without holding the lock, so Core 0 is never blocked for
//! the duration of an SPI transfer.

use core::cell::RefCell;

use critical_section::Mutex;
use esp_hal::{Blocking, delay::Delay, gpio::Output, spi::master::Spi};
use protopensource_core::{
    constants::{COLOR_DEPTH, DISPLAY_SHOW_TIME_US, MUX_DELAY_US, ROW_SHIFT_BYTES, SCAN_ROWS},
    pxmatrix::PxMatrixBuffer,
};

/// Framebuffer shared between Core 0 (renders faces) and Core 1 (refreshes
/// the panels).
///
/// Access is always guarded by [`critical_section::with`], which on the
/// dual-core ESP32 disables interrupts and takes a cross-core spinlock.
pub static FRAMEBUFFER: Mutex<RefCell<PxMatrixBuffer>> =
    Mutex::new(RefCell::new(PxMatrixBuffer::new()));

/// Replaces the contents of the shared [`FRAMEBUFFER`] with `frame`.
///
/// Renderers draw into a private [`PxMatrixBuffer`] and publish it with this
/// function, so the critical section only lasts for a single 6,144-byte copy
/// instead of the whole drawing operation.
pub fn publish_frame(frame: &PxMatrixBuffer) {
    critical_section::with(|cs| {
        *FRAMEBUFFER.borrow_ref_mut(cs) = *frame;
    });
}

/// Address (row select) lines of the HUB75 connector.
pub struct AddressPins<'d> {
    /// Row address bit 0 (`P_A`, GPIO19).
    pub a: Output<'d>,
    /// Row address bit 1 (`P_B`, GPIO23).
    pub b: Output<'d>,
    /// Row address bit 2 (`P_C`, GPIO18).
    pub c: Output<'d>,
    /// Row address bit 3 (`P_D`, GPIO5).
    pub d: Output<'d>,
    /// Row address bit 4 (`P_E`, GPIO15).
    ///
    /// Only used by 1/32 scan panels; with `begin(16)` PxMatrix never drives
    /// it, so it is configured `Low` and left there.
    pub e: Output<'d>,
}

/// Owns every peripheral needed to refresh the LED matrix and implements the
/// PxMatrix `display()` scan algorithm.
pub struct PxMatrixDriver<'d> {
    /// SPI2 (HSPI) master bound to SCK = GPIO14 and MOSI = GPIO13 only.
    spi: Spi<'d, Blocking>,
    /// Latch / strobe line (`P_LAT`, GPIO22), idle `Low`.
    latch: Output<'d>,
    /// Active-low output enable (`P_OE`, GPIO16); `High` blanks the panel.
    output_enable: Output<'d>,
    /// Row address lines A–E.
    address: AddressPins<'d>,
    /// Busy-wait delay provider used for the mux settle and show times.
    delay: Delay,
    /// Bit-plane shown by the next [`PxMatrixDriver::display_refresh_cycle`]
    /// call (PxMatrix `_display_color`), always in `0..COLOR_DEPTH`.
    current_plane: usize,
}

impl<'d> PxMatrixDriver<'d> {
    /// Creates a driver from already configured peripherals.
    ///
    /// The caller is expected to have configured `latch` as `Low`,
    /// `output_enable` as `High` (blanked) and every address pin as `Low`.
    pub fn new(
        spi: Spi<'d, Blocking>,
        latch: Output<'d>,
        output_enable: Output<'d>,
        address: AddressPins<'d>,
        delay: Delay,
    ) -> Self {
        Self {
            spi,
            latch,
            output_enable,
            address,
            delay,
            current_plane: 0,
        }
    }

    /// Runs one PxMatrix `display(DISPLAY_SHOW_TIME_US)` pass.
    ///
    /// For every scan row `0..SCAN_ROWS` of the current bit-plane this:
    ///
    /// 1. selects the row on the address lines (`set_mux`), waiting
    ///    `MUX_DELAY_US` after each line,
    /// 2. copies the row's 96 shift bytes out of [`FRAMEBUFFER`] inside a
    ///    tiny critical section and shifts them out over SPI,
    /// 3. pulses `LAT` high then low (`latch`),
    /// 4. drives `OE` low for the plane's show time and back high.
    ///
    /// Afterwards the bit-plane counter advances, so four consecutive calls
    /// produce one complete 4-bit binary-coded-modulation frame, exactly like
    /// PxMatrix.
    pub fn display_refresh_cycle(&mut self) {
        let plane = self.current_plane;
        let show_time_us = PxMatrixBuffer::plane_show_time_us(DISPLAY_SHOW_TIME_US, plane);

        for row in 0..SCAN_ROWS {
            self.set_mux(row);

            let row_bytes: [u8; ROW_SHIFT_BYTES] = critical_section::with(|cs| {
                *FRAMEBUFFER.borrow_ref(cs).row_plane_bytes(plane, row)
            });
            // A blocking SPI master write cannot meaningfully fail here; an
            // error must never stop the refresh loop, so it is ignored.
            let _ = self.spi.write(&row_bytes);

            self.latch(show_time_us);
        }

        self.current_plane = (plane + 1) % COLOR_DEPTH;
    }

    /// Port of `PxMATRIX::set_mux` for a 1/16 scan panel.
    ///
    /// Writes address bits A, B, C and D in that order and waits
    /// `MUX_DELAY_US` after each one (`setMuxDelay(2, 2, 2, 2, 2)`). `P_E` is
    /// only driven for row patterns of 32 or more, so it stays `Low`.
    fn set_mux(&mut self, row: usize) {
        let Self { address, delay, .. } = self;
        let lines: [(&mut Output<'d>, usize); 4] = [
            (&mut address.a, 0x01),
            (&mut address.b, 0x02),
            (&mut address.c, 0x04),
            (&mut address.d, 0x08),
        ];
        for (pin, mask) in lines {
            if row & mask != 0 {
                pin.set_high();
            } else {
                pin.set_low();
            }
            delay.delay_micros(MUX_DELAY_US);
        }
        // 1/16 scan: keep E low (no settle delay, PxMatrix never writes it).
        address.e.set_low();
    }

    /// Port of `PxMATRIX::latch` for shift-register driver chips.
    ///
    /// Pulses `LAT` high then low to transfer the shifted row into the output
    /// registers, then (if `show_time_us > 0`) enables the outputs by pulling
    /// `OE` low for `show_time_us` microseconds before blanking again.
    fn latch(&mut self, show_time_us: u32) {
        self.latch.set_high();
        self.latch.set_low();
        if show_time_us > 0 {
            self.output_enable.set_low();
            self.delay.delay_micros(show_time_us);
            self.output_enable.set_high();
        }
    }
}
