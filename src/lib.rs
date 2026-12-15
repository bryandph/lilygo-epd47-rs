//! Simple driver for the LilyGo T5 4.7 inch E-Ink Display.
//! The driver only supports the V2.3 hardware variant (ESP32-S3)
//!
//! This library depends on alloc and requires you to set up a global allocator
//! for the PSRAM.
//!
//! Built using [`esp-hal`] and [`embedded-graphics`]
//!
//! [`esp-hal`]: https://github.com/esp-rs/esp-hal
//! [`embedded-graphics`]: https://docs.rs/embedded-graphics/

#![no_std]

extern crate alloc;

pub mod display;

#[cfg(feature = "embedded-graphics")]
pub mod graphics;

mod battery;
mod ed047tc1;
mod rmt;

/// Errors
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    /// RMT peripheral error
    Rmt(esp_hal::rmt::TxError),
    /// DMA error
    Dma(esp_hal::dma::DmaError),
    /// LCD_CAM configuration error
    Config,
    /// Provided pixel coordinates exceed the display boundary.
    OutOfBounds,
    /// Provided color exceeds the allowed range of 0x0 - 0x0F
    InvalidColor,
    Unknown,
}

type Result<T> = core::result::Result<T, Error>;

pub use crate::{
    battery::Battery,
    display::{Display, DrawMode},
    ed047tc1::PinConfig,
};

/// Convenience macro to build the pin config struct.
#[macro_export]
macro_rules! pin_config {
    ($($name:ident),*) => {
        $(
            lilygo_epd47::PinConfig {
                data0: $name.GPIO6,
                data1: $name.GPIO7,
                data2: $name.GPIO4,
                data3: $name.GPIO5,
                data4: $name.GPIO2,
                data5: $name.GPIO3,
                data6: $name.GPIO8,
                data7: $name.GPIO1,
                cfg_data: $name.GPIO13,
                cfg_clk: $name.GPIO12,
                cfg_str: $name.GPIO0,
                lcd_dc: $name.GPIO40,
                lcd_wrx: $name.GPIO41,
                rmt: $name.GPIO38,
                rmt_channel: $name.RMT_CH0,
                dma_channel: $name.DMA_CH0,
            }
        )*
    }
}
