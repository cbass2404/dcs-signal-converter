//! VIRPIL Controls devices, over the LED feature report.
//!
//! One SetFeature of report `0x02` carries the 20 LEDs of one board, each a
//! colour byte `1 0 bb gg rr`, two bits a channel; a byte of `00` leaves its
//! LED as it is. See docs/PROTOCOL-VIRPIL.md, where every byte was measured.
//!
//! Every unit is one the user added, found by its serial number through
//! [`dsc_device::virpil::find`]. A lamp's part id is the board byte and its
//! index the LED number, so a write needs nothing looked up but the colour.
//!
//! Writes are volatile: nothing reaches the device's saved configuration,
//! so a change goes out at once, as many times as the cockpit asks. The
//! exit sends the reset report, which hands every LED back to the colours
//! the user saved in VPC rather than leaving the device dark.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use dsc_config::{DeviceSpec, DisplayCatalogue, HidPlace, LampColour, VIRPIL_PROTOCOL};
use dsc_device::virpil::{find, units, Board, Unit, LEDS_PER_BOARD};
use dsc_engine::{LcdWrite, LedWrite};
use hidapi::{HidApi, HidDevice};

use super::{Found, Panel, Protocol, Sent};

/// The LED report's id.
const REPORT_ID: u8 = 0x02;

/// The board byte that puts every LED back to the VPC profile's colours.
const RESET: u8 = 0x64;

/// The report, id included: 37 bytes.
const REPORT_LEN: usize = 37;

/// Where LED 1's byte sits in the report.
const FIRST_LED: usize = 5;

/// The report for `board`, LED n's byte at `leds[n - 1]`.
fn report(board: u8, leds: &[u8; LEDS_PER_BOARD as usize]) -> [u8; REPORT_LEN] {
    let mut r = [0u8; REPORT_LEN];
    r[0] = REPORT_ID;
    r[1] = board;
    r[FIRST_LED..FIRST_LED + leds.len()].copy_from_slice(leds);
    r
}

/// A channel's level, 0 to 3, from a full byte: VIRPIL's own tool takes
/// `00`, `40`, `80` and `FF`, and anything between goes to the nearest.
fn level(channel: u8) -> u8 {
    ((u16::from(channel) * 3 + 127) / 255) as u8
}

/// The colour byte for `colour` at `value` out of `max`.
///
/// The brightness is a step of three above off, as the device has levels:
/// 0 is off, and the rest of the range in thirds is dim, medium and full.
/// Each channel is scaled to that step, rounding up, so a lamp that is on is
/// never dark for a colour too faint to dim.
fn colour_byte(colour: LampColour, value: u8, max: u8) -> u8 {
    if value == 0 || max == 0 {
        return 0x80;
    }
    let value = u16::from(value.min(max));
    let max = u16::from(max);
    let step = (value * 3).div_ceil(max).clamp(1, 3);
    let scale = |c: u8| ((u16::from(level(c)) * step).div_ceil(3)) as u8;
    0x80 | scale(colour.r) | (scale(colour.g) << 2) | (scale(colour.b) << 4)
}

pub struct Virpil {
    /// Held rather than rebuilt per call: it caches the device list that
    /// enumerating and opening both read.
    api: HidApi,
}

impl Virpil {
    pub fn new() -> Result<Self> {
        Ok(Virpil {
            api: HidApi::new().context("opening HID API")?,
        })
    }

    fn units(&self) -> Vec<Unit> {
        units(&self.api)
    }
}

fn place(spec: &DeviceSpec) -> Result<&HidPlace> {
    spec.hid
        .as_ref()
        .with_context(|| format!("{} does not say where to find it", spec.display_name))
}

impl Protocol for Virpil {
    fn name(&self) -> &'static str {
        VIRPIL_PROTOCOL
    }

    fn present(&self) -> Result<Vec<Found>> {
        Ok(self
            .units()
            .into_iter()
            .map(|u| Found {
                ident: format!("pid 0x{:04x}", u.pid),
                product: u.product,
                serial: u.serial_number,
            })
            .collect())
    }

    fn is_connected(&self, spec: &DeviceSpec) -> Result<bool> {
        Ok(find(place(spec)?, &self.units()).is_some())
    }

    fn refresh(&mut self) -> Result<()> {
        self.api
            .refresh_devices()
            .context("listing the HID devices again")
    }

    fn open(&self, spec: &DeviceSpec, _displays: &DisplayCatalogue) -> Result<Box<dyn Panel>> {
        let units = self.units();
        let unit = find(place(spec)?, &units)
            .with_context(|| format!("{} is not plugged in", spec.display_name))?;
        let mut lamps = HashMap::new();
        for (part, led) in spec.leds() {
            if Board::from_id(part.part_id).is_none() {
                bail!(
                    "{} has a lamp on part {:#x}, which is no VIRPIL board",
                    spec.display_name,
                    part.part_id
                );
            }
            if !(1..=LEDS_PER_BOARD).contains(&led.index) {
                bail!(
                    "{}'s {} is LED {}; a board's are 1 to {LEDS_PER_BOARD}",
                    spec.display_name,
                    led.name,
                    led.index
                );
            }
            let colour = led.colour.unwrap_or(LampColour::GREEN);
            lamps.insert((part.part_id, led.index), (colour, led.max_value()));
        }
        let dev = self
            .api
            .open_path(&unit.path)
            .with_context(|| format!("opening {}", spec.display_name))?;
        Ok(Box::new(VirpilPanel {
            dev,
            key: spec.key.clone(),
            lamps,
            shown: HashMap::new(),
            pending: BTreeMap::new(),
            sent: Sent::default(),
        }))
    }
}

struct VirpilPanel {
    dev: HidDevice,
    key: String,
    /// Each lamp's own colour at full and its range, by part (board) and
    /// index (LED number). A profile row naming a colour overrides it.
    lamps: HashMap<(u32, u8), (LampColour, u8)>,
    /// The byte each LED was last sent.
    shown: HashMap<(u32, u8), u8>,
    /// Bytes to send at the next flush, per board. `00` leaves an LED alone.
    pending: BTreeMap<u8, [u8; LEDS_PER_BOARD as usize]>,
    sent: Sent,
}

impl VirpilPanel {
    fn send(&mut self, report: &[u8; REPORT_LEN]) -> Result<()> {
        let start = Instant::now();
        let result = self.dev.send_feature_report(report);
        self.sent.writing += start.elapsed();
        result.with_context(|| format!("writing {} LEDs", self.key))?;
        self.sent.reports += 1;
        self.sent.bytes += REPORT_LEN as u64;
        Ok(())
    }
}

impl Panel for VirpilPanel {
    /// Collected for the flush, which writes one report per board changed.
    fn set_lamp(&mut self, w: &LedWrite) -> Result<()> {
        let at = (w.id.part_id, w.id.index);
        let Some(&(own, max)) = self.lamps.get(&at) else {
            bail!(
                "{} has no LED {} on board {:#x}",
                self.key,
                w.id.index,
                w.id.part_id
            );
        };
        // The profile's colour for the block lighting it, else the light's
        // own from User Devices.
        let byte = colour_byte(w.colour.unwrap_or(own), w.value, max);
        let board = w.id.part_id as u8;
        let slot = usize::from(w.id.index - 1);
        let queued = self.pending.get(&board).is_some_and(|l| l[slot] != 0);
        if !queued && self.shown.get(&at) == Some(&byte) {
            return Ok(());
        }
        self.pending
            .entry(board)
            .or_insert([0; LEDS_PER_BOARD as usize])[slot] = byte;
        Ok(())
    }

    fn write_display(&mut self, w: &LcdWrite) -> Result<()> {
        bail!("{} has no display to write {}", self.key, w.display)
    }

    fn flush(&mut self) -> Result<()> {
        for (board, leds) in std::mem::take(&mut self.pending) {
            self.send(&report(board, &leds))?;
            for (i, &byte) in leds.iter().enumerate() {
                if byte != 0 {
                    self.shown.insert((u32::from(board), i as u8 + 1), byte);
                }
            }
        }
        Ok(())
    }

    fn ready_at(&self, _w: &LcdWrite) -> Option<Instant> {
        None
    }

    fn sent(&self) -> Sent {
        self.sent
    }

    /// Anything held, then the reset: every LED back to the user's own VPC
    /// colours, written or not.
    fn finish(&mut self) -> Result<()> {
        self.flush()?;
        self.send(&report(RESET, &[0; LEDS_PER_BOARD as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: LampColour = LampColour::GREEN;

    fn rgb(r: u8, g: u8, b: u8) -> LampColour {
        LampColour { r, g, b }
    }

    /// The bytes PROTOCOL-VIRPIL.md gives, from `VPC_LED_Control.exe`.
    #[test]
    fn full_colours_are_the_measured_bytes() {
        assert_eq!(colour_byte(rgb(0xFF, 0, 0), 255, 255), 0x83);
        assert_eq!(colour_byte(GREEN, 255, 255), 0x8C);
        assert_eq!(colour_byte(rgb(0, 0, 0xFF), 255, 255), 0xB0);
        assert_eq!(colour_byte(rgb(0xFF, 0xFF, 0xFF), 255, 255), 0xBF);
    }

    #[test]
    fn off_is_0x80_and_never_the_byte_that_leaves_an_led_alone() {
        assert_eq!(colour_byte(GREEN, 0, 255), 0x80);
        assert_eq!(colour_byte(rgb(0, 0, 0), 255, 255), 0x80);
    }

    #[test]
    fn a_dimmer_is_three_steps_above_off() {
        let g = |v| (colour_byte(GREEN, v, 255) >> 2) & 3;
        let steps: Vec<u8> = [1, 85, 86, 170, 171, 255].map(g).to_vec();
        assert_eq!(steps, [1, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn an_indicator_on_is_full() {
        assert_eq!(colour_byte(GREEN, 1, 1), 0x8C);
    }

    #[test]
    fn a_faint_colour_stays_lit_when_dimmed() {
        // 40 is the lowest level: dim, it still shows rather than going off.
        assert_eq!(colour_byte(rgb(0x40, 0, 0), 1, 255), 0x81);
        // Four levels cannot hold every hue dimmed: amber at medium rounds
        // red and green to the same level.
        assert_eq!(
            colour_byte(rgb(0xFF, 0x80, 0), 128, 255),
            0x80 | 2 | (2 << 2)
        );
        assert_eq!(
            colour_byte(rgb(0xFF, 0x80, 0), 255, 255),
            0x80 | 3 | (2 << 2)
        );
    }

    #[test]
    fn a_channel_takes_the_nearest_of_four_levels() {
        let levels: Vec<u8> = [0x00, 0x30, 0x40, 0x80, 0xC0, 0xFF].map(level).to_vec();
        assert_eq!(levels, [0, 1, 1, 2, 2, 3]);
    }

    #[test]
    fn the_report_is_37_bytes_with_led_1_at_byte_5() {
        let mut leds = [0u8; 20];
        leds[0] = 0x8C;
        leds[19] = 0x80;
        let r = report(0x67, &leds);
        assert_eq!(r.len(), 37);
        assert_eq!(&r[..6], &[0x02, 0x67, 0, 0, 0, 0x8C]);
        assert_eq!(r[24], 0x80);
        assert!(r[25..].iter().all(|&b| b == 0));
    }

    #[test]
    fn the_reset_is_board_0x64_and_nothing_else() {
        let r = report(RESET, &[0; 20]);
        assert_eq!(&r[..2], &[0x02, 0x64]);
        assert!(r[2..].iter().all(|&b| b == 0));
    }
}
