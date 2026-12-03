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
//! saved when the user added it: vendor and product id, then the serial
//! number to tell two of the same board apart, then the port it was on.
//!
//! Only one program can hold a COM port. A port DCSBIOSBridge has open
//! fails to open here, and the error says so.

use std::collections::HashMap;
use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use dsc_bios::Image;
use dsc_config::{BiosTarget, DeviceSpec, DisplayCatalogue, SerialPlace, SKETCH_PROTOCOL};
use dsc_engine::{LcdWrite, LedWrite};
use serialport::{SerialPortInfo, SerialPortType};

use super::{Found, Panel, Protocol, Sent};

/// How often everything held goes again, changed or not. DCS-BIOS re-sends
/// its whole map every few hundred ms; this only has to catch a board that
/// reset or dropped bytes, so once a second is plenty.
const RESEND_EVERY: Duration = Duration::from_secs(1);

/// A USB serial port as the system lists it.
#[derive(Debug, Clone)]
pub struct Port {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub serial_number: String,
}

fn usb_ports() -> Vec<Port> {
    serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter_map(
            |SerialPortInfo {
                 port_name,
                 port_type,
             }| match port_type {
                SerialPortType::UsbPort(u) => Some(Port {
                    name: port_name,
                    vid: u.vid,
                    pid: u.pid,
                    serial_number: u.serial_number.unwrap_or_default(),
                }),
                _ => None,
            },
        )
        .collect()
}

/// The port `place` names among `ports`, if it can be told apart.
///
/// A serial number, when the board has one, decides. Without one, a single
/// board of that kind is the one; with several, only the port it was added
/// on can say which, and if that has gone there is no telling.
pub fn find<'a>(place: &SerialPlace, ports: &'a [Port]) -> Option<&'a Port> {
    let mut same: Vec<&Port> = ports
        .iter()
        .filter(|p| p.vid == place.vid && p.pid == place.pid)
        .collect();
    if !place.serial_number.is_empty() {
        same.retain(|p| p.serial_number == place.serial_number);
        return same.first().copied();
    }
    if same.len() == 1 {
        return same.first().copied();
    }
    same.into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(&place.port))
}

pub struct Sketch {
    ports: Vec<Port>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, serial: &str) -> Port {
        Port {
            name: name.into(),
            vid: 0x2355,
            pid: 0x8071,
            serial_number: serial.into(),
        }
    }

    fn place(serial: &str, at: &str) -> SerialPlace {
        SerialPlace {
            vid: 0x2355,
            pid: 0x8071,
            serial_number: serial.into(),
            port: at.into(),
            baud: dsc_config::DEFAULT_BAUD,
            dtr: false,
        }
    }

    #[test]
    fn a_serial_number_finds_its_board_on_any_port() {
        let ports = [port("COM3", "A1"), port("COM7", "B2")];
        assert_eq!(find(&place("B2", "COM3"), &ports).unwrap().name, "COM7");
        assert!(find(&place("C3", "COM3"), &ports).is_none());
    }

    #[test]
    fn without_a_serial_number_one_board_is_the_one_and_two_need_the_port() {
        let one = [port("COM9", "")];
        assert_eq!(find(&place("", "COM3"), &one).unwrap().name, "COM9");
        let two = [port("COM3", ""), port("COM4", "")];
        assert_eq!(find(&place("", "com4"), &two).unwrap().name, "COM4");
        assert!(find(&place("", "COM5"), &two).is_none());
    }

    #[test]
    fn another_kind_of_board_is_never_taken() {
        let mut other = port("COM3", "A1");
        other.pid = 0x0001;
        assert!(find(&place("", "COM3"), &[other]).is_none());
    }
}
