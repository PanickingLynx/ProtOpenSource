//! ProtOpenSource ESP32 firmware (Rust port of the V1.5 PlatformIO sketch).
//!
//! # Core split
//!
//! * **Core 1 (APP_CPU)** owns SPI2 and the HUB75 control lines and runs the
//!   PxMatrix-compatible refresh loop forever: wait `REFRESH_DELAY_MS`, then
//!   [`display_driver::PxMatrixDriver::display_refresh_cycle`] (the V1.5
//!   `Task2code` with `delay(1); display.display(50);`).
//! * **Core 0 (PRO_CPU)** shows the `"ProtOS"` / `"V1.5"` start-up splash and
//!   then loops forever: sample the MAX4466 microphone on ADC2 / GPIO12, pick
//!   a mouth sprite with the V1.5 threshold ladder, draw it mirrored on both
//!   panels and hold it for `SPEAK_HOLD_MS`.
//!
//! # Pin map (see `doc/ESP32-TO-P3MATRIX.pdf`)
//!
//! | Signal | GPIO | Peripheral |
//! |--------|------|------------|
//! | MIC    | 12   | ADC2 (11 dB attenuation) |
//! | SCK    | 14   | SPI2 |
//! | MOSI   | 13   | SPI2 |
//! | LAT    | 22   | output, idle `Low` |
//! | OE     | 16   | output, idle `High` (blanked) |
//! | A/B/C/D/E | 19/23/18/5/15 | outputs, idle `Low` |
//!
//! GPIO12 is deliberately **not** bound as SPI MISO: it is the microphone
//! input, and the panels are write-only anyway.

#![no_std]
#![no_main]
#![deny(missing_docs)]

mod display_driver;

use esp_backtrace as _;
use esp_hal::{
    analog::adc::{Adc, AdcConfig, Attenuation},
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
    main,
    spi::{
        BitOrder, Mode,
        master::{Config as SpiConfig, Spi},
    },
    system::{CpuControl, Stack},
    time::Rate,
};
use protopensource_core::{
    constants::{
        LOWER_STARTUP_WAIT_MS, PXMATRIX_SPI_FREQUENCY_HZ, REFRESH_DELAY_MS, SPEAK_HOLD_MS,
        UPPER_STARTUP_WAIT_MS,
    },
    pxmatrix::PxMatrixBuffer,
    visor::{draw_face, render_lower_startup, render_upper_startup, select_mouth_sprite},
};

use crate::display_driver::{AddressPins, PxMatrixDriver, publish_frame};

esp_bootloader_esp_idf::esp_app_desc!();

/// Size in bytes of the stack given to the Core 1 display refresh loop
/// (the V1.5 FreeRTOS task used 11,000 bytes; rounded up to 12 KiB).
const APP_CORE_STACK_SIZE: usize = 12_288;

/// Stack memory for Core 1 (APP_CPU).
///
/// Only ever borrowed once, in [`main`], when it is handed to
/// [`CpuControl::start_app_core`].
static mut APP_CORE_STACK: Stack<APP_CORE_STACK_SIZE> = Stack::new();

/// Firmware entry point, running on Core 0 (PRO_CPU).
///
/// Configures every peripheral, starts the display refresh loop on Core 1,
/// shows the start-up splash and then runs the microphone → mouth sprite
/// loop forever.
#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    // --- HUB75 display (driven from Core 1) --------------------------------
    let spi = Spi::new(
        peripherals.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_hz(PXMATRIX_SPI_FREQUENCY_HZ))
            .with_mode(Mode::_0)
            .with_write_bit_order(BitOrder::MsbFirst),
    )
    .expect("invalid SPI2 configuration")
    .with_sck(peripherals.GPIO14)
    .with_mosi(peripherals.GPIO13);

    let output_config = OutputConfig::default();
    let latch = Output::new(peripherals.GPIO22, Level::Low, output_config);
    let output_enable = Output::new(peripherals.GPIO16, Level::High, output_config);
    let address = AddressPins {
        a: Output::new(peripherals.GPIO19, Level::Low, output_config),
        b: Output::new(peripherals.GPIO23, Level::Low, output_config),
        c: Output::new(peripherals.GPIO18, Level::Low, output_config),
        d: Output::new(peripherals.GPIO5, Level::Low, output_config),
        e: Output::new(peripherals.GPIO15, Level::Low, output_config),
    };
    let mut driver = PxMatrixDriver::new(spi, latch, output_enable, address, delay);

    let mut cpu_control = CpuControl::new(peripherals.CPU_CTRL);
    let app_core_stack_ptr = &raw mut APP_CORE_STACK;
    // SAFETY: `APP_CORE_STACK` is only referenced here, exactly once, so this
    // is the sole live `&mut` to it for the rest of the program.
    let app_core_stack = unsafe { &mut *app_core_stack_ptr };
    let _app_core_guard = cpu_control
        .start_app_core(app_core_stack, move || {
            loop {
                delay.delay_millis(REFRESH_DELAY_MS);
                driver.display_refresh_cycle();
            }
        })
        .expect("failed to start the display refresh loop on Core 1");

    // --- Microphone (Core 0) ------------------------------------------------
    let mut adc2_config = AdcConfig::new();
    let mut mic_pin = adc2_config.enable_pin(peripherals.GPIO12, Attenuation::_11dB);
    let mut adc2 = Adc::new(peripherals.ADC2, adc2_config).expect("invalid ADC2 configuration");

    // --- Start-up splash ----------------------------------------------------
    let mut fb = PxMatrixBuffer::new();
    render_upper_startup(&mut fb);
    publish_frame(&fb);
    delay.delay_millis(UPPER_STARTUP_WAIT_MS);
    render_lower_startup(&mut fb);
    publish_frame(&fb);
    delay.delay_millis(LOWER_STARTUP_WAIT_MS);

    // --- speak() loop -------------------------------------------------------
    loop {
        // A transient ADC2 error falls back to 0 (closed mouth) instead of
        // panicking and resetting the visor.
        let microphone_level = nb::block!(adc2.read_oneshot(&mut mic_pin)).unwrap_or(0);
        let sprite = select_mouth_sprite(i32::from(microphone_level));
        draw_face(&mut fb, 0, 0, sprite.as_bytes());
        publish_frame(&fb);
        delay.delay_millis(SPEAK_HOLD_MS);
    }
}
