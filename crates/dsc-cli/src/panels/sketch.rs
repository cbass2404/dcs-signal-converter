//! Boards running a DCS-BIOS Arduino sketch, on a COM port.
//!
//! The sketch was built to read DCS-BIOS's export stream, as DCSBIOSBridge
//! copies it to the port, and listens to the addresses it was compiled with.
//! We take the bridge's place and send frames in DCS-BIOS's format holding
//! only the outputs the user declared for the board, each a field of a word
//! (see [`dsc_config::BiosTarget`]). The rest of the stream never reaches
//! it, so another aircraft's control at the same address cannot drive it.
//!
//! A sketch cannot say what it is, so a board is found by the USB identity
//! saved when the user added it, as [`dsc_device::sketch::find`] says.
//!
//! Only one program can hold a COM port. A port DCSBIOSBridge has open
//! fails to open here, and the error says so.

use std::collections::HashMap;
use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use dsc_bios::Image;
use dsc_config::{BiosTarget, DeviceSpec, DisplayCatalogue, SerialPlace, SKETCH_PROTOCOL};
use dsc_device::sketch::{find, usb_ports, UsbPort};
use dsc_engine::{LcdWrite, LedWrite};

use super::{Found, Panel, Protocol, Sent};

/// How often everything held goes again, changed or not. DCS-BIOS resends
/// its map only two words a frame, up to 20 s for a large module; a board that
/// reset or dropped bytes should not wait that long, and once a second is
/// plenty.
const RESEND_EVERY: Duration = Duration::from_secs(1);

pub struct Sketch {
    ports: Vec<UsbPort>,
}

impl Sketch {
    pub fn new() -> Sketch {
        Sketch { ports: usb_ports() }
    }
}

fn place(spec: &DeviceSpec) -> Result<&SerialPlace> {
    spec.serial
        .as_ref()
        .with_context(|| format!("{} does not say where to find it", spec.display_name))
}

impl Protocol for Sketch {
    fn name(&self) -> &'static str {
        SKETCH_PROTOCOL
    }

    /// Nothing: any USB serial port could hold a sketch, and listing every
    /// one as this protocol's would only mislead the log.
    fn present(&self) -> Result<Vec<Found>> {
        Ok(Vec::new())
    }

    fn is_connected(&self, spec: &DeviceSpec) -> Result<bool> {
        Ok(find(place(spec)?, &self.ports).is_some())
    }

    fn refresh(&mut self) -> Result<()> {
        self.ports = usb_ports();
        Ok(())
    }

    fn open(&self, spec: &DeviceSpec, _displays: &DisplayCatalogue) -> Result<Box<dyn Panel>> {
        let place = place(spec)?;
        let port = find(place, &self.ports)
            .with_context(|| format!("{} is not plugged in", spec.display_name))?;
        let serial = serialport::new(&port.name, place.baud)
            .timeout(Duration::from_millis(200))
            .dtr_on_open(place.dtr)
            .open()
            .with_context(|| {
                format!(
                    "opening {} on {}; if DCSBIOSBridge has the port, close it or take {} out of it",
                    spec.display_name, port.name, port.name
                )
            })?;
        let targets = spec
            .parts
            .iter()
            .flat_map(|part| {
                part.leds
                    .iter()
                    .filter_map(move |l| l.bios.clone().map(|t| ((part.part_id, l.index), t)))
            })
            .collect();
        Ok(Box::new(SketchPanel {
            out: serial,
            key: spec.key.clone(),
            targets,
            image: Image::new(),
            sent: Sent::default(),
        }))
    }
}

struct SketchPanel {
    out: Box<dyn serialport::SerialPort>,
    key: String,
    /// Each output's field, by part and index.
    targets: HashMap<(u32, u8), BiosTarget>,
    image: Image,
    sent: Sent,
}

impl SketchPanel {
    fn send(&mut self, frame: &[u8]) -> Result<()> {
        let start = Instant::now();
        let written = self.out.write_all(frame).and_then(|()| self.out.flush());
        self.sent.writing += start.elapsed();
        written.with_context(|| format!("writing to {}", self.key))?;
        self.sent.reports += 1;
        self.sent.bytes += frame.len() as u64;
        Ok(())
    }
}

impl Panel for SketchPanel {
    fn set_lamp(&mut self, w: &LedWrite) -> Result<()> {
        let Some(t) = self.targets.get(&(w.id.part_id, w.id.index)) else {
            bail!(
                "{} has no output {} on part {}",
                self.key,
                w.id.index,
                w.id.part_id
            );
        };
        self.image
            .set(t.address, t.mask, t.shift, t.field_value(w.value));
        Ok(())
    }

    fn write_display(&mut self, w: &LcdWrite) -> Result<()> {
        bail!("{} has no display to write {}", self.key, w.display)
    }

    /// One frame for the batch, holding every word that changed in it.
    fn flush(&mut self) -> Result<()> {
        match self.image.frame() {
            Some(frame) => self.send(&frame),
            None => Ok(()),
        }
    }

    fn ready_at(&self, _w: &LcdWrite) -> Option<Instant> {
        None
    }

    fn sent(&self) -> Sent {
        self.sent
    }

    fn check_every(&self) -> Option<Duration> {
        Some(RESEND_EVERY)
    }

    /// Everything again, for a board that reset or missed a frame. A board
    /// nothing has been set on yet is sent nothing.
    fn check(&mut self) -> Result<()> {
        if self.image.is_empty() {
            return Ok(());
        }
        let frame = self.image.frame_all();
        self.send(&frame)
    }

    fn finish(&mut self) -> Result<()> {
        self.flush()
    }
}
