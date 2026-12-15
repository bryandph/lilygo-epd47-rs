#![no_std]
#![no_main]

extern crate alloc;
extern crate lilygo_epd47;

use core::format_args;

use embedded_graphics::prelude::*;
use embedded_graphics_core::{
    pixelcolor::{Gray4, GrayColor},
    primitives::Rectangle,
};
use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    rtc_cntl::{reset_reason, sleep::{LowPower, RtcSleepConfig}, wakeup_cause, SocResetReason},
    system::Cpu,
    time::{Duration, Instant},
};
use lilygo_epd47::{pin_config, Display, DrawMode};
use u8g2_fonts::FontRenderer;

static FONT: FontRenderer = FontRenderer::new::<u8g2_fonts::fonts::u8g2_font_spleen16x32_mr>();

#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut CYCLE: u16 = 0;

#[esp_hal::ram(unstable(rtc_fast, persistent))]
// Only store plain integers in RTC memory; reconstruct the graphics type after wake.
static mut LAST_RECT: [u32; 4] = [0; 4];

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
    let mut rtc = LowPower::new(peripherals.LPWR);

    let reason = reset_reason(Cpu::ProCpu).unwrap_or(SocResetReason::ChipPowerOn);
    let wake_reason = wakeup_cause();

    // turn screen on
    display.power_on();
    delay.delay_millis(20);
    // clear
    let (cycle, [x, y, width, height]) = if reason == SocResetReason::CoreDeepSleep {
        unsafe { (CYCLE, LAST_RECT) }
    } else {
        (0, [0; 4])
    };
    let last_rect = Rectangle::new(Point::new(x as i32, y as i32), Size::new(width, height));

    if cycle > 0 && cycle % 5 != 0 {
        display.fill_solid(&last_rect, Gray4::WHITE).unwrap();
        display.flush(DrawMode::WhiteOnBlack).unwrap();
    } else {
        display.clear().unwrap();
    }
    // write out reset and wake reason
    let rect = FONT
        .render_aligned(
            format_args!(
                "Reset Reason: {:?}\nWake reason: {:?}\nCycle: {}\nRect: ({}, {}, {}, {})",
                reason,
                wake_reason,
                cycle,
                last_rect.top_left.x,
                last_rect.top_left.y,
                last_rect.size.width,
                last_rect.size.height,
            ),
            Point::new(
                display.bounding_box().center().x,
                display.bounding_box().center().y,
            ),
            u8g2_fonts::types::VerticalPosition::Baseline,
            u8g2_fonts::types::HorizontalAlignment::Center,
            u8g2_fonts::types::FontColor::WithBackground {
                fg: Gray4::BLACK,
                bg: Gray4::WHITE,
            },
            &mut display,
        )
        .unwrap();
    display.flush(DrawMode::BlackOnWhite).unwrap();
    // turn screen off
    display.power_off();
    unsafe {
        if let Some(rect) = rect {
            LAST_RECT = [
                rect.top_left.x as u32,
                rect.top_left.y as u32,
                rect.size.width,
                rect.size.height,
            ];
        }
        CYCLE = cycle.wrapping_add(1);
    }

    delay.delay_millis(100);

    let mut rtc_cfg = RtcSleepConfig::deep();
    rtc_cfg.set_rtc_fastmem_pd_en(false);
    rtc_cfg.set_rtc_slowmem_pd_en(false);

    rtc.set_wakeup_deadline(Instant::now() + Duration::from_secs(30));
    rtc.sleep_deep(rtc_cfg);
}
