//! The WinCtrl / WinWing panels, over [`wctrl_hid`].
//!
//! Everything peculiar to these panels is here: that a lamp is addressed by
//! part and index, that a pixel screen shows nothing until it is committed,
//! that a text grid has to be declared and given a font before it draws, and
//! that two screens sent back to back garble unless there is a gap between
//! them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use dsc_config::mcdu_font::{font_upload, McduFont, PacketMap, UploadStep};
use dsc_config::{DeviceSpec, DisplayCatalogue, Transport};
use dsc_engine::{GridPlacement, LcdWrite, LedWrite};
use hidapi::HidApi;
use wctrl_hid::{Device, GridCell};

use super::{Found, Panel, Protocol, Sent};

/// Text screens sent back to back can garble; WwDevicesDotnet leaves this
/// long after each one for the same reason. A text screen is not ready again
/// until this long after its last paint finished ([`Panel::ready_at`]), and
/// the panel's writer holds a sooner paint, as the latest screen, until it
/// is. Nothing else waits: the writer is this panel's own thread.
///
/// The pixel and segment screens are always ready: neither is known to need
/// a gap. Whether the text grid acknowledges a screen, which would say when
/// it is ready instead of this, has not been captured.
const TEXT_GRID_GAP: Duration = Duration::from_millis(40);

/// How long the parts are given to answer the heartbeat when a throttle with
/// grip motors, or a device with a part listed under more than one id, is
/// opened. They answer within a few milliseconds; this is the whole wait,
/// paid once per open.
const PARTS_ANSWER_WITHIN: Duration = Duration::from_millis(250);

pub struct Wctrl {
    /// Held rather than rebuilt per call: it caches the device list that
    /// enumerating and opening both read.
    api: HidApi,
}

impl Wctrl {
    pub fn new() -> Result<Self> {
        Ok(Wctrl {
            api: HidApi::new().context("opening HID API")?,
        })
    }
}

impl Protocol for Wctrl {
    fn name(&self) -> &'static str {
        dsc_config::DEFAULT_PROTOCOL
    }

    fn present(&self) -> Result<Vec<Found>> {
        Ok(wctrl_hid::enumerate(&self.api)
            .into_iter()
            .map(|d| Found {
                ident: format!("pid 0x{:04x}", d.product_id),
                product: d.product,
                serial: d.serial,
            })
            .collect())
    }

    fn is_connected(&self, spec: &DeviceSpec) -> Result<bool> {
        Ok(wctrl_hid::enumerate(&self.api)
            .iter()
            .any(|d| spec.usb_pid.contains(d.product_id)))
    }

    fn refresh(&mut self) -> Result<()> {
        self.api
            .refresh_devices()
            .context("listing the HID devices again")
    }

    fn open(&self, spec: &DeviceSpec, displays: &DisplayCatalogue) -> Result<Box<dyn Panel>> {
        // Whichever of its ids it is plugged in under: a throttle base's
        // changes with the grips fitted to it.
        let pid = wctrl_hid::enumerate(&self.api)
            .iter()
            .map(|d| d.product_id)
            .find(|p| spec.usb_pid.contains(*p))
            .with_context(|| format!("{} is not plugged in", spec.display_name))?;
        let dev = Device::open(&self.api, pid)
            .with_context(|| format!("opening {}", spec.display_name))?;
        // Which parts are really there. On a throttle with motors in its
        // grips the pid says which combination it enumerated as, but the
        // parts that answer are what is fitted; on a device with a part
        // listed under more than one id, the one that answers is the one to
        // write to. Asked only of those, so opening any other panel costs
        // nothing more.
        let ask = spec
            .parts
            .iter()
            .any(|p| p.motor.is_some() || !p.other_part_ids.is_empty());
        let fitted = if ask {
            dev.discover_parts(PARTS_ANSWER_WITHIN).ok()
        } else {
            None
        };
        let routes = routes(spec, fitted.as_deref());
        Ok(Box::new(WctrlPanel {
            dev,
            fitted,
            routes,
            key: spec.key.clone(),
            displays: displays.clone(),
            font: None,
            declared: HashMap::new(),
            pending: Vec::new(),
            ready_at: HashMap::new(),
        }))
    }
}

/// Where each part listed under more than one id is written: the first of its
/// ids that answered the heartbeat, keyed by the part's own id, the first
/// listed. A part whose first id answered, or none of whose ids did, or a
/// board that did not answer at all, is not in it and keeps its first id.
fn routes(spec: &DeviceSpec, answered: Option<&[u32]>) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    let Some(answered) = answered else {
        return out;
    };
    for part in &spec.parts {
        if let Some(id) = part.part_ids().find(|id| answered.contains(id)) {
            if id != part.part_id {
                out.insert(part.part_id, id);
            }
        }
    }
    out
}

struct WctrlPanel {
    dev: Device,
    /// The parts that answered the heartbeat at open, on a device with a
    /// motor part or a part listed under more than one id.
    fitted: Option<Vec<u32>>,
    /// The id each part is really written to, where it is not the part's
    /// own. Everything above the wire, the engine's writes included, names a
    /// part by its own id; [`WctrlPanel::wire`] swaps it on the way out.
    routes: HashMap<u32, u32>,
    /// The device's key, for error messages, since a write names the device it
    /// was meant for and a commit does not.
    key: String,
    displays: DisplayCatalogue,
    /// The font this panel's text grid holds: `None` until the grid has been
    /// declared this run, `Some(None)` once declared with no font sent. The
    /// panel keeps no font across a power cycle and cannot be asked which it
    /// has, so a run starts by assuming nothing.
    font: Option<Option<String>>,
    /// The origin and columns each text grid, by part, was last declared
    /// with, so a blank screen after a wider aircraft's page still puts the
    /// grid back, and a grid that moved has the old one's pixels cleared.
    declared: HashMap<u32, ((u16, u16), u16)>,
    /// Parts written to since the last flush, each to be committed once.
    pending: Vec<u32>,
    /// When each text grid, by part, is ready for its next paint.
    ready_at: HashMap<u32, Instant>,
}

impl WctrlPanel {
    /// The id a write to `part` goes out under on this board.
    fn wire(&self, part: u32) -> u32 {
        self.routes.get(&part).copied().unwrap_or(part)
    }

    /// Get a text grid ready for `w`: declared, and holding the font it needs.
    ///
    /// The font upload is the panel's whole glyph set, about 600 reports, so it
    /// goes out only when the font changes, not per paint. It resets the grid
    /// to the size SimAppPro uses, so the grid is declared again after it,
    /// exactly as WwDevicesDotnet does.
    fn prepare_text_grid(&mut self, w: &LcdWrite) -> Result<()> {
        let grid = self
            .displays
            .get(&w.display)
            .and_then(|d| d.text.as_ref())
            .with_context(|| format!("display {} has no text grid", w.display))?;
        // The aircraft's own grid where its CDU is another width.
        let placed = w.grid.unwrap_or(GridPlacement {
            columns: grid.columns,
            origin: (grid.origin[0], grid.origin[1]),
            font_origin: (grid.font_origin[0], grid.font_origin[1]),
        });
        let (width, origin, font_origin) = (placed.columns, placed.origin, placed.font_origin);
        let (rows, columns) = (grid.rows as u16, width as u16);
        let part = self.wire(w.part_id);
        let was = self.declared.get(&w.part_id).copied();
        let resized = was != Some((origin, columns));
        // A grid that moved leaves the old one's pixels beside it; a first
        // declaration this run does not know where the last run's was.
        if was.is_none_or(|(o, _)| o != origin) {
            self.dev.clear_surface(part)?;
        }
        let upload = match (&w.font, &self.font) {
            (Some(want), Some(Some(held))) if want == held && !resized => return Ok(()),
            (Some(want), Some(Some(held))) if want == held => None,
            (Some(want), _) => Some(want.clone()),
            (None, Some(_)) if !resized => return Ok(()),
            (None, _) => None,
        };
        self.dev.declare_grid(part, origin, rows, columns)?;
        self.declared.insert(w.part_id, (origin, columns));
        if let Some(file) = &upload {
            self.dev
                .paint_grid(&vec![GridCell::BLANK; grid.rows * width])?;
            let map = PacketMap::load(&grid.path(&grid.upload))?;
            let font = McduFont::load(&grid.path(file))?;
            let at = font_origin;
            for step in font_upload(&map, &font, part, at, 255)? {
                match step {
                    UploadStep::Report(r) => {
                        self.dev.send_screen_reports(std::slice::from_ref(&r))?;
                    }
                    UploadStep::SetLed { index, value } => {
                        self.dev.set_led(part, index, value)?;
                    }
                }
            }
            self.dev.declare_grid(part, origin, rows, columns)?;
        }
        self.font = Some(upload.or_else(|| self.font.clone().flatten()));
        Ok(())
    }

    /// Paint a whole text screen now, and note when the grid is ready again.
    fn paint_text(&mut self, w: &LcdWrite) -> Result<()> {
        let mut result = self.prepare_text_grid(w);
        if result.is_ok() {
            let cells: Vec<GridCell> = dsc_config::text_cells(&w.bytes)
                .into_iter()
                .map(|c| GridCell {
                    ch: c.ch,
                    fg: c.fg,
                    bg: c.bg,
                    small: c.small,
                })
                .collect();
            result = self.dev.paint_grid(&cells).map_err(Into::into);
        }
        // The gap follows even a failed paint: the next one is the
        // correction, and sending it at once is what garbles.
        self.ready_at
            .insert(w.part_id, Instant::now() + TEXT_GRID_GAP);
        result.with_context(|| format!("writing {} text screen", w.device))
    }
}

impl Panel for WctrlPanel {
    fn set_lamp(&mut self, w: &LedWrite) -> Result<()> {
        self.dev
            .set_led(self.wire(w.id.part_id), w.id.index, w.value)
            .with_context(|| format!("writing {} index {}", w.id.device, w.id.index))
    }

    fn write_display(&mut self, w: &LcdWrite) -> Result<()> {
        match w.transport {
            Transport::Segment => self
                .dev
                .set_lcd(self.wire(w.part_id), w.group, &w.bytes)
                .with_context(|| format!("writing {} display group {}", w.device, w.group)),
            Transport::Pixel => {
                self.dev
                    .write_pixels(self.wire(w.part_id), w.offset, &w.bytes)
                    .with_context(|| format!("writing {} screen from row {}", w.device, w.group))?;
                // Nothing is on the glass until the batch is flushed.
                if !self.pending.contains(&w.part_id) {
                    self.pending.push(w.part_id);
                }
                Ok(())
            }
            // Every text write is the whole screen. The writer calls this only
            // once the grid is ready, having held any sooner paint.
            Transport::Text => self.paint_text(w),
        }
    }

    fn ready_at(&self, w: &LcdWrite) -> Option<Instant> {
        match w.transport {
            Transport::Text => self
                .ready_at
                .get(&w.part_id)
                .copied()
                .filter(|t| *t > Instant::now()),
            Transport::Segment | Transport::Pixel => None,
        }
    }

    fn flush(&mut self) -> Result<()> {
        for part in std::mem::take(&mut self.pending) {
            self.dev
                .commit_pixels(self.wire(part))
                .with_context(|| format!("committing {} screen", self.key))?;
        }
        Ok(())
    }

    fn fitted(&self) -> Option<Vec<u32>> {
        self.fitted.clone()
    }

    fn sent(&self) -> Sent {
        let t = self.dev.traffic();
        Sent {
            reports: t.reports,
            bytes: t.bytes,
            writing: t.writing,
            // Counted by the writer, which does the replacing.
            superseded: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> DeviceSpec {
        serde_json::from_str(
            r#"{"key": "UFC", "display_name": "UFC", "usb_pid": [48862, 48094],
                "parts": [{"part_id": [48848, 48080], "name": "UFC1"},
                          {"part_id": 48654, "name": "HUD1"}]}"#,
        )
        .unwrap()
    }

    /// The newer board answers the UFC under its other id, so writes to the
    /// UFC go out under that one; the HUD, the same on both, is untouched.
    #[test]
    fn a_part_is_written_under_the_id_that_answered() {
        let routes = routes(&spec(), Some(&[48080, 48654]));
        assert_eq!(routes, HashMap::from([(48848, 48080)]));
    }

    /// The first board answers under the first id, and a board that did not
    /// answer at all is written as the file's first id says.
    #[test]
    fn the_first_id_stands_unless_another_answered() {
        assert!(routes(&spec(), Some(&[48848, 48654])).is_empty());
        assert!(routes(&spec(), Some(&[])).is_empty());
        assert!(routes(&spec(), None).is_empty());
    }
}
