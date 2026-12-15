#![no_std]
#![no_main]

// Adapted from https://github.com/Xinyuan-LilyGO/LilyGo-EPD47/blob/master/examples/screen_repair/screen_repair.ino

extern crate lilygo_epd47;

use esp_backtrace as _;
use esp_hal::delay::Delay;
use lilygo_epd47::{pin_config, Display};

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());

    // Create PSRAM allocator
    let psram = esp_hal::psram::PsramConfig {
        mode: esp_hal::psram::PsramMode::OctalSpi,
        ..Default::default()
    };
    esp_alloc::psram_allocator!(peripherals.PSRAM, esp_hal::psram, psram);

    let rmt = esp_hal::rmt::Rmt::new(peripherals.RMT, Default::default()).unwrap();
    let mut display = Display::new(pin_config!(peripherals), peripherals.LCD_CAM, &rmt)
        .expect("Failed to initialize display");

    let delay = Delay::new();
    display.power_on();
    delay.delay_millis(10);
    display.repair(delay).unwrap();
    display.power_off();

    loop {}
}
