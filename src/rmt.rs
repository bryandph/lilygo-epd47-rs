use esp_hal::{
    gpio::{interconnect::PeripheralOutput, Level},
    rmt::{self, PulseCode, Tx, TxChannelConfig, TxChannelCreator},
    time::Rate,
    Blocking,
};

pub(crate) struct Rmt<'a> {
    tx_channel: Option<rmt::Channel<'a, Blocking, Tx>>,
}

impl<'a> Rmt<'a> {
    pub(crate) fn new(
        rmt_peripheral: esp_hal::peripherals::RMT<'a>,
        rmt_pin: impl PeripheralOutput<'a>,
    ) -> Self {
        let rmt =
            rmt::Rmt::new(rmt_peripheral, Rate::from_mhz(80)).expect("Failed to initialize RMT");

        let tx_channel = rmt
            .channel0
            .configure_tx(rmt_pin, Self::channel_config())
            .expect("Failed to configure RMT TX channel");

        Rmt {
            tx_channel: Some(tx_channel),
        }
    }

    fn channel_config() -> TxChannelConfig {
        TxChannelConfig::default()
            .with_clk_divider(8)
            .with_idle_output_level(Level::Low)
            .with_idle_output(true)
            .with_carrier_modulation(false)
            .with_carrier_level(Level::Low)
    }

    /// Send a pulse on the CKV pin and block until complete.
    ///
    /// All pulses are blocking because esp-hal 1.0.0's
    /// `SingleShotTxTransaction` Drop impl calls `stop_tx()`, which kills
    /// fire-and-forget pulses immediately.
    ///
    /// When `high == 0`, the C driver's `pulse_ckv_ticks(0, N)` remaps to:
    ///   level0=HIGH, duration0=N, level1=LOW, duration1=0
    /// This sends a CKV HIGH pulse for N ticks, then immediately goes LOW.
    /// It is NOT a no-op — the gate driver needs this pulse.
    pub(crate) fn pulse(&mut self, high: u16, low: u16) -> Result<(), crate::Error> {
        // Match C driver's pulse_ckv_ticks behavior:
        // high>0: {HIGH for high, LOW for low}
        // high==0: {HIGH for low, LOW for 0} (remapped — still a real pulse!)
        let (high_time, low_time) = if high == 0 {
            if low == 0 {
                return Ok(()); // truly nothing to send
            }
            (low, 1) // use 1 tick LOW to avoid end-marker ambiguity
        } else {
            (high, low)
        };
        let tx_channel = self.tx_channel.take().ok_or(crate::Error::Unknown)?;
        let data = [
            PulseCode::new(Level::High, high_time, Level::Low, low_time),
            PulseCode::new(Level::Low, 0, Level::Low, 0),
        ];
        let tx = tx_channel.transmit(&data).map_err(crate::Error::Rmt)?;
        self.tx_channel = Some(
            tx.wait()
                .map_err(|(err, _)| err)
                .map_err(crate::Error::Rmt)?,
        );
        Ok(())
    }
}
