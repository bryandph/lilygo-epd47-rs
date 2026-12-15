use esp_hal::{
    gpio::{interconnect::PeripheralOutput, Level},
    peripherals::RMT_CH0,
    rmt::{self, PulseCode, TxChannel, TxConfig},
    time::Rate,
    Blocking,
};

pub(crate) struct Rmt<'a> {
    tx_channel: TxChannel<'a, Blocking>,
}

impl<'a> Rmt<'a> {
    pub(crate) fn new(
        rmt: &'a rmt::Rmt<'a>,
        channel: RMT_CH0<'a>,
        pin: impl PeripheralOutput<'a>,
    ) -> crate::Result<Self> {
        // CKV uses 100 ns ticks. Reject rounding rather than change panel timing.
        let rate = Rate::from_mhz(10);
        let tx_channel = rmt
            .tx_channel(channel, TxConfig::default().with_tick_rate(rate))
            .map_err(|_| crate::Error::Config)?
            .with_pin(pin);
        if tx_channel.tick_rate() != rate {
            return Err(crate::Error::Config);
        }
        Ok(Self { tx_channel })
    }

    /// Send a CKV pulse and wait for completion. The channel idles low.
    pub(crate) fn pulse(&mut self, high: u16, low: u16) -> crate::Result<()> {
        // The panel's (0, N) command means N ticks HIGH, not an end marker.
        let (high, low) = match (high, low) {
            (0, 0) => return Ok(()),
            (0, n) => (n, 1),
            pair => pair,
        };
        self.tx_channel
            .transmit(&[PulseCode::new(Level::High, high, Level::Low, low)])
            .map_err(crate::Error::Rmt)
    }
}
