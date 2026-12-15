use esp_hal::{
    dma::DmaTxBuf,
    dma_tx_buffer,
    gpio::{Level, Output, OutputConfig},
    lcd_cam::{
        lcd::i8080::{self, Command},
        LcdCam,
    },
    peripherals,
    time::Rate,
    Blocking,
};

use crate::rmt;

// C driver uses (960 + 32) / 4 = 248 bytes (32 dummy bytes for timing headroom)
const DMA_BUFFER_SIZE: usize = 248;

struct ConfigRegister {
    latch_enable: bool,
    power_disable: bool,
    pos_power_enable: bool,
    neg_power_enable: bool,
    stv: bool,
    /// Called "scan_direction" in C driver. Controls gate driver scan
    /// direction. Set true during power_on (same as C driver's
    /// ep_scan_direction = true).
    power_enable: bool,
    mode: bool,
    output_enable: bool,
}

impl Default for ConfigRegister {
    fn default() -> Self {
        ConfigRegister {
            latch_enable: false,
            power_disable: true,
            pos_power_enable: false,
            neg_power_enable: false,
            stv: true,
            power_enable: true,
            mode: false,
            output_enable: false,
        }
    }
}

struct ConfigWriter<'a> {
    pin_data: Output<'a>,
    pin_clk: Output<'a>,
    pin_str: Output<'a>,
    config: ConfigRegister,
}

impl<'a> ConfigWriter<'a> {
    fn new(
        data: impl esp_hal::gpio::OutputPin + 'a,
        clk: impl esp_hal::gpio::OutputPin + 'a,
        str: impl esp_hal::gpio::OutputPin + 'a,
    ) -> Self {
        ConfigWriter {
            pin_data: Output::new(data, Level::High, OutputConfig::default()),
            pin_clk: Output::new(clk, Level::High, OutputConfig::default()),
            pin_str: Output::new(str, Level::Low, OutputConfig::default()),
            config: ConfigRegister::default(),
        }
    }

    fn write(&mut self) {
        self.pin_str.set_low();
        self.write_bool(self.config.output_enable);
        self.write_bool(self.config.mode);
        self.write_bool(self.config.power_enable);
        self.write_bool(self.config.stv);
        self.write_bool(self.config.neg_power_enable);
        self.write_bool(self.config.pos_power_enable);
        self.write_bool(self.config.power_disable);
        self.write_bool(self.config.latch_enable);
        self.pin_str.set_high();
    }

    #[inline(always)]
    fn write_bool(&mut self, v: bool) {
        self.pin_clk.set_low();
        self.pin_data.set_level(match v {
            true => Level::High,
            false => Level::Low,
        });
        self.pin_clk.set_high();
    }
}

/// Pin configuration for the ED047TC1 display controller.
///
/// In esp-hal 1.0, GPIO pins and DMA channels are peripheral singletons
/// with lifetimes.
pub struct PinConfig<'a> {
    pub data0: peripherals::GPIO6<'a>,
    pub data1: peripherals::GPIO7<'a>,
    pub data2: peripherals::GPIO4<'a>,
    pub data3: peripherals::GPIO5<'a>,
    pub data4: peripherals::GPIO2<'a>,
    pub data5: peripherals::GPIO3<'a>,
    pub data6: peripherals::GPIO8<'a>,
    pub data7: peripherals::GPIO1<'a>,
    pub cfg_data: peripherals::GPIO13<'a>,
    pub cfg_clk: peripherals::GPIO12<'a>,
    pub cfg_str: peripherals::GPIO0<'a>,
    pub lcd_dc: peripherals::GPIO40<'a>,
    pub lcd_wrx: peripherals::GPIO41<'a>,
    pub rmt: peripherals::GPIO38<'a>,
    pub rmt_channel: peripherals::RMT_CH0<'a>,
    pub dma_channel: peripherals::DMA_CH0<'a>,
}

pub(crate) struct ED047TC1<'a> {
    i8080: Option<i8080::I8080<'a, Blocking>>,
    cfg_writer: ConfigWriter<'a>,
    rmt: rmt::Rmt<'a>,
    dma_buf: Option<DmaTxBuf>,
}

impl<'a> ED047TC1<'a> {
    pub(crate) fn new(
        pins: PinConfig<'a>,
        lcd_cam: peripherals::LCD_CAM<'a>,
        rmt: &'a esp_hal::rmt::Rmt<'a>,
    ) -> crate::Result<Self> {
        // init lcd_cam
        let lcd_cam = LcdCam::new(lcd_cam);

        // init panel config writer
        let mut cfg_writer = ConfigWriter::new(pins.cfg_data, pins.cfg_clk, pins.cfg_str);
        cfg_writer.write();

        let dma_buf = Some(dma_tx_buffer!(DMA_BUFFER_SIZE).map_err(|_| crate::Error::Config)?);

        // I8080 config matching C driver's dc_levels:
        //   dc_idle_level = 0 (LOW)  — STH LOW between transfers (we force HIGH via
        // GPIO)   dc_cmd_level  = 1 (HIGH) — STH HIGH during command phase (=
        // START HORIZONTAL)   dc_dummy_level = 0 (LOW)
        //   dc_data_level  = 0 (LOW) — STH LOW while pixel data is clocked in
        // C driver: pclk_hz = 10 * 1000 * 1000 (10 MHz pixel clock)
        let config = i8080::Config::default()
            .with_frequency(Rate::from_mhz(10))
            .with_cd_idle_edge(false)
            .with_cd_cmd_edge(true)
            .with_cd_dummy_edge(false)
            .with_cd_data_edge(false);

        // PinConfig field names match the C driver's data_gpio_nums[] index:
        //   PinConfig::data0 (GPIO6) = C's data_gpio_nums[0] = D6
        //   PinConfig::data1 (GPIO7) = C's data_gpio_nums[1] = D7
        //   PinConfig::data2 (GPIO4) = C's data_gpio_nums[2] = D4
        //   ...etc. Sequential assignment is correct.
        let i8080 = i8080::I8080::new(lcd_cam.lcd, pins.dma_channel, config)
            .map_err(|_| crate::Error::Config)?
            .with_data0(pins.data0)
            .with_data1(pins.data1)
            .with_data2(pins.data2)
            .with_data3(pins.data3)
            .with_data4(pins.data4)
            .with_data5(pins.data5)
            .with_data6(pins.data6)
            .with_data7(pins.data7)
            .with_dc(pins.lcd_dc)
            .with_wrx(pins.lcd_wrx);

        let ctrl = ED047TC1 {
            i8080: Some(i8080),
            cfg_writer,
            rmt: rmt::Rmt::new(rmt, pins.rmt_channel, pins.rmt)?,
            dma_buf,
        };
        Ok(ctrl)
    }

    pub(crate) fn power_on(&mut self) {
        self.cfg_writer.config.power_enable = true;
        self.cfg_writer.config.power_disable = false;
        self.cfg_writer.write();
        busy_delay(100 * 240);
        self.cfg_writer.config.neg_power_enable = true;
        self.cfg_writer.write();
        busy_delay(500 * 240);
        self.cfg_writer.config.pos_power_enable = true;
        self.cfg_writer.write();
        busy_delay(100 * 240);
        self.cfg_writer.config.stv = true;
        self.cfg_writer.write();
    }

    /// Power off sequence matching C driver's epd_poweroff().
    /// Note: C driver does NOT clear ep_scan_direction (power_enable) or
    /// ep_mode here.
    pub(crate) fn power_off(&mut self) {
        self.cfg_writer.config.pos_power_enable = false;
        self.cfg_writer.write();
        busy_delay(10 * 240);
        self.cfg_writer.config.neg_power_enable = false;
        self.cfg_writer.write();
        busy_delay(100 * 240);
        self.cfg_writer.config.power_disable = true;
        self.cfg_writer.write();
        self.cfg_writer.config.stv = false;
        self.cfg_writer.write();
    }

    pub(crate) fn frame_start(&mut self) -> crate::Result<()> {
        self.cfg_writer.config.mode = true;
        self.cfg_writer.write();

        self.rmt.pulse(10, 10)?;

        // "This is very timing-sensitive!" — C driver comment
        self.cfg_writer.config.stv = false;
        self.cfg_writer.write();
        busy_delay(240); // 1µs

        // CRITICAL: CKV pulse with STV LOW→HIGH transition DURING the pulse.
        // C driver uses non-blocking RMT: CKV goes HIGH, then STV transitions
        // to HIGH while CKV is still HIGH. The gate driver needs STV=HIGH when
        // CKV falls to exit reset mode and begin scanning.
        // Raw GPIO is used because esp-hal's RMT is blocking (Drop stops TX).
        ckv_pulse_with_stv_transition(&mut self.cfg_writer);

        self.rmt.pulse(0, 100)?; // 10µs CKV pulse (matching C driver)

        self.cfg_writer.config.output_enable = true;
        self.cfg_writer.write();
        self.rmt.pulse(10, 10)?;

        Ok(())
    }

    pub(crate) fn latch_row(&mut self) {
        self.cfg_writer.config.latch_enable = true;
        self.cfg_writer.write();

        self.cfg_writer.config.latch_enable = false;
        self.cfg_writer.write();
    }

    pub(crate) fn skip(&mut self) -> crate::Result<()> {
        self.rmt.pulse(45, 5)?;
        Ok(())
    }

    /// Output one row of pixel data to the display.
    ///
    /// `output_time` is in RMT ticks (0.1µs each, 10MHz clock).
    /// The contrast_cycles arrays and clear time (50) are already in ticks.
    /// C driver: `epd_output_row(output_time_dus)` →
    /// `pulse_ckv_ticks(output_time_dus, 50, false)`.
    pub(crate) fn output_row(&mut self, output_time: u16) -> crate::Result<()> {
        self.latch_row();
        // CKV pulse: values are already in RMT ticks (0.1µs resolution).
        // C driver: pulse_ckv_ticks(output_time, 50, false) — 50 ticks = 5µs LOW.
        self.rmt.pulse(output_time, 50)?;

        // I8080 transfer: the LCD_CAM peripheral automatically controls DC (STH).
        // DC goes HIGH during command phase (STH start pulse), then LOW during
        // data phase (pixel data clocked in), then returns to dc_idle (LOW).
        // No manual GPIO management needed — the C driver's fast_gpio_set_hi(STH)
        // is actually a no-op for GPIO40 (bug: only handles GPIO 0-31).
        let i8080 = self.i8080.take().ok_or(crate::Error::Unknown)?;
        let mut dma_buf = self.dma_buf.take().ok_or(crate::Error::Unknown)?;
        dma_buf.set_length(dma_buf.capacity());
        let tx = i8080
            .send(Command::<u8>::One(0), 0, dma_buf)
            .map_err(|(err, i8080, buf)| {
                self.dma_buf = Some(buf);
                self.i8080 = Some(i8080);
                crate::Error::Dma(err)
            })?;
        let (result, i8080, dma_buf) = tx.wait();
        result.map_err(crate::Error::Dma)?;
        self.i8080 = Some(i8080);
        self.dma_buf = Some(dma_buf);

        Ok(())
    }

    // FIX: C driver sets ep_mode = false in epd_end_frame().
    // Original Rust driver incorrectly had mode = true.
    pub(crate) fn frame_end(&mut self) -> crate::Result<()> {
        self.cfg_writer.config.output_enable = false;
        self.cfg_writer.write();
        self.cfg_writer.config.mode = false;
        self.cfg_writer.write();
        self.rmt.pulse(10, 10)?;
        self.rmt.pulse(10, 10)?;

        Ok(())
    }

    pub(crate) fn set_buffer(&mut self, data: &[u8]) -> crate::Result<()> {
        let mut dma_buf = self.dma_buf.take().ok_or(crate::Error::Unknown)?;
        let slice = dma_buf.as_mut_slice();
        slice.fill(0);
        slice[..data.len()].copy_from_slice(data);
        dma_buf.set_length(dma_buf.capacity());
        self.dma_buf = Some(dma_buf);
        Ok(())
    }
}

/// CKV pulse with STV LOW→HIGH transition during the HIGH phase.
///
/// Matches the C driver's non-blocking `pulse_ckv_us(10, 10, false)` followed
/// by `config_reg.ep_stv = true; push_cfg()`. The gate driver needs to see
/// STV=HIGH when CKV falls to exit reset mode and begin row scanning.
///
/// Uses raw GPIO register writes to bypass the blocking RMT driver for this
/// single pulse. RMT control of GPIO38 is saved and restored.
fn ckv_pulse_with_stv_transition(cfg_writer: &mut ConfigWriter) {
    const GPIO_BASE: u32 = 0x6000_4000;
    const GPIO_OUT1_W1TS: u32 = GPIO_BASE + 0x0014;
    const GPIO_OUT1_W1TC: u32 = GPIO_BASE + 0x0018;
    const GPIO_ENABLE1_W1TS: u32 = GPIO_BASE + 0x0030;
    const GPIO_FUNC_OUT_SEL_BASE: u32 = GPIO_BASE + 0x0554;

    const CKV_GPIO: u32 = 38;
    const CKV_BIT: u32 = 1 << (CKV_GPIO - 32);

    let out_sel_addr = (GPIO_FUNC_OUT_SEL_BASE + CKV_GPIO * 4) as *mut u32;

    unsafe {
        // Save current GPIO38 output function (RMT signal routing)
        let saved_out_sel = core::ptr::read_volatile(out_sel_addr);

        // Switch GPIO38 to simple GPIO output (bypass RMT)
        core::ptr::write_volatile(out_sel_addr, 0x100);
        core::ptr::write_volatile(GPIO_ENABLE1_W1TS as *mut u32, CKV_BIT);

        // CKV goes HIGH — gate driver sees rising edge with STV=LOW (reset)
        core::ptr::write_volatile(GPIO_OUT1_W1TS as *mut u32, CKV_BIT);

        // Wait ~2µs for gate driver to register the reset
        busy_delay(240 * 2);

        // STV transitions HIGH while CKV is still HIGH
        cfg_writer.config.stv = true;
        cfg_writer.write();

        // Hold CKV HIGH for ~8µs more (total ~10µs HIGH, matching C driver)
        busy_delay(240 * 8);

        // CKV goes LOW — gate driver sees STV=HIGH on falling edge → scan mode
        core::ptr::write_volatile(GPIO_OUT1_W1TC as *mut u32, CKV_BIT);

        // LOW phase ~10µs (matching C driver's pulse_ckv_us(10, 10))
        busy_delay(240 * 10);

        // Restore GPIO38 to RMT control
        core::ptr::write_volatile(out_sel_addr, saved_out_sel);
    }
}

#[inline(always)]
fn busy_delay(wait_cycles: u32) {
    let target = cycles() + wait_cycles as u64;
    while cycles() < target {}
}

#[inline(always)]
fn cycles() -> u64 {
    esp_hal::xtensa_lx::timer::get_cycle_count() as u64
}
