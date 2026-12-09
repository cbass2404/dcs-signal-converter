//! Decoder for the DCS-BIOS export stream.
//!
//! DCS-BIOS broadcasts a byte stream of write accesses into a flat 16-bit
//! address space:
//!
//! ```text
//! 55 55 55 55 | addr(u16 LE) count(u16 LE) data… | addr count data… | …
//! ```
//!
//! `55 55 55 55` is the frame sync.
//!
//! **What changed goes at once; the rest comes round slowly.** Each export
//! frame, 30 a second by default, carries the words whose value moved, and
//! `MemoryMap:autosyncStep` marks two more dirty so they go again whether they
//! moved or not. A module's whole map is therefore resent once every
//! `words / 2 / 30` seconds: 7.5 s for the A-10C, 16 s for the AH-64D, nearly
//! 20 s for the F-15E. The metadata map that carries `_ACFT_NAME` is a few
//! words, so it comes round almost every frame. That word was once measured
//! arriving every 300 ms and taken for the whole map, which it is not (#183).
//!
//! Two consequences. The daemon can be started at any time, including mid
//! mission: the aircraft is known within a frame, and every signal it reads
//! arrives within one resync cycle. Until a word arrives nothing is held for
//! it, so a lamp it gates stays off and a seat-bound field stays blank. And
//! many writes carry a value the address already holds, the resync's and the
//! unchanged neighbours `flushData` packs in between two changed words, which
//! is why `BiosState::apply` reports whether the word actually moved.
//!
//! On aircraft change DCS-BIOS also sets every value back to nil
//! (`BIOSStateMachine` calls `memoryMap:clearValues()`), so each is sent as
//! soon as the module's export hooks next produce it. That flood is what the
//! engine syncs against. A value that stays nil, such as one a multiplayer
//! server withholds, is never sent, not even by the resync.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use socket2::{Domain, Protocol as SockProtocol, SockAddr, Socket, Type};

/// Default multicast group and port from `BIOSConfig.lua`.
pub const MULTICAST_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 50, 10);
pub const MULTICAST_PORT: u16 = 5010;

/// Where optional DCS-BIOS-shaped sources send their frames: unicast to
/// loopback, so no other DCS-BIOS client sees addresses it does not know.
/// 16539 is the converter's instance lock. See `docs/SOURCES.md`.
pub const SOURCES_PORT: u16 = 16540;

/// Most source datagrams read per [`Listener::recv`], so a source flooding the
/// port cannot keep DCS-BIOS's own stream waiting.
const SOURCES_PER_RECV: usize = 64;

const SYNC_BYTE: u8 = 0x55;
const SYNC_RUN: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Sync,
    AddressLow,
    AddressHigh,
    CountLow,
    CountHigh,
    DataLow,
    DataHigh,
}

/// One 16-bit word written to the address space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Write {
    pub address: u16,
    pub value: u16,
}

/// Byte-at-a-time state machine over the export stream.
///
/// Resynchronises on any run of four `0x55` bytes, so a dropped datagram costs
/// at most the remainder of one frame.
#[derive(Debug)]
pub struct Decoder {
    state: State,
    sync_run: u8,
    address: u16,
    count: u16,
    data: u16,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        Decoder {
            state: State::Sync,
            sync_run: 0,
            address: 0,
            count: 0,
            data: 0,
        }
    }

    /// Feed one byte; returns a completed write, if this byte finished one.
    pub fn push(&mut self, byte: u8) -> Option<Write> {
        // Sync detection runs in parallel with decoding, exactly as the
        // reference clients do: four 0x55 bytes always restart the frame,
        // wherever they appear.
        if byte == SYNC_BYTE {
            self.sync_run += 1;
            if self.sync_run == SYNC_RUN {
                self.state = State::AddressLow;
                self.sync_run = 0;
                return None;
            }
        } else {
            self.sync_run = 0;
        }

        match self.state {
            State::Sync => None,
            State::AddressLow => {
                self.address = byte as u16;
                self.state = State::AddressHigh;
                None
            }
            State::AddressHigh => {
                self.address |= (byte as u16) << 8;
                self.state = State::CountLow;
                None
            }
            State::CountLow => {
                self.count = byte as u16;
                self.state = State::CountHigh;
                None
            }
            State::CountHigh => {
                self.count |= (byte as u16) << 8;
                self.state = if self.count == 0 {
                    State::AddressLow
                } else {
                    State::DataLow
                };
                None
            }
            State::DataLow => {
                self.data = byte as u16;
                self.state = State::DataHigh;
                None
            }
            State::DataHigh => {
                self.data |= (byte as u16) << 8;
                let write = Write {
                    address: self.address,
                    value: self.data,
                };
                self.address = self.address.wrapping_add(2);
                self.count = self.count.saturating_sub(2);
                self.state = if self.count == 0 {
                    State::AddressLow
                } else {
                    State::DataLow
                };
                Some(write)
            }
        }
    }

    /// Feed a datagram, collecting every completed write.
    pub fn push_slice(&mut self, bytes: &[u8], out: &mut Vec<Write>) {
        for &b in bytes {
            if let Some(w) = self.push(b) {
                out.push(w);
            }
        }
    }
}

/// The address space as last seen.
#[derive(Debug, Default)]
pub struct BiosState {
    words: HashMap<u16, u16>,
}

impl BiosState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store one word, reporting whether it actually changed.
    ///
    /// DCS-BIOS also resends words that did not move: its slow resync, and
    /// the unchanged neighbours it packs between two changed words. Telling
    /// those from a real change is what lets a caller skip work for a cockpit
    /// that is sitting still, which is most of the time.
    pub fn apply(&mut self, write: Write) -> bool {
        self.words.insert(write.address, write.value) != Some(write.value)
    }

    pub fn word(&self, address: u16) -> Option<u16> {
        self.words.get(&address).copied()
    }

    /// Read one signal, as the catalogue describes it.
    ///
    /// A shift of 16 or more reads 0 rather than overflowing. DCS-BIOS ships
    /// such entries (the Mi-24P's `PLT_WIPER_OFF` is `mask: 0, shift: 16`), and
    /// a plain `>>` panics on them in a debug build.
    pub fn value(&self, address: u16, mask: u16, shift: u8) -> Option<u16> {
        self.word(address)
            .map(|w| (w & mask).checked_shr(u32::from(shift)).unwrap_or(0))
    }

    /// The raw bytes of a string signal: `len` of them starting at `address`,
    /// two per word, low byte first. `None` until every word has been seen.
    fn bytes(&self, address: u16, len: u16) -> Option<Vec<u8>> {
        let mut bytes = Vec::with_capacity(len as usize);
        for i in 0..len.div_ceil(2) {
            let word = self.word(address.wrapping_add(i * 2))?;
            bytes.push((word & 0xff) as u8);
            bytes.push((word >> 8) as u8);
        }
        bytes.truncate(len as usize);
        Some(bytes)
    }

    /// Read a string signal as a name: truncated at the first NUL and trimmed.
    ///
    /// This is what `_ACFT_NAME` wants. It is the wrong reader for anything
    /// that will be drawn on a display; see [`BiosState::text`].
    pub fn string(&self, address: u16, len: u16) -> Option<String> {
        let mut bytes = self.bytes(address, len)?;
        if let Some(nul) = bytes.iter().position(|&b| b == 0) {
            bytes.truncate(nul);
        }
        Some(String::from_utf8_lossy(&bytes).trim_end().to_string())
    }

    /// Read a string signal as a display field: the full `len` bytes, with NUL
    /// treated as a blank rather than a terminator, and nothing trimmed.
    ///
    /// Where the characters sit inside the field is information, not padding to
    /// be tidied away. The Hornet UFC scratchpad is right aligned in its window,
    /// so trimming would shift every character into the wrong cell, and a field
    /// that has gone blank would read as absent rather than as blank.
    ///
    /// One byte is one character, read as Latin-1, not UTF-8. DCS-BIOS sends
    /// the symbols a CDU draws as single bytes above ASCII: the A-10C module's
    /// `cdu_replace_map` turns its arrows into `0xBB` and `0xAB`, `»` and `«`.
    /// Decoded as UTF-8 each of those is invalid and becomes the same
    /// replacement character, so they could not be told apart, and a field
    /// would stop being one character per cell.
    pub fn text(&self, address: u16, len: u16) -> Option<String> {
        Some(
            self.bytes(address, len)?
                .into_iter()
                .map(|b| if b == 0 { ' ' } else { char::from(b) })
                .collect(),
        )
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn clear(&mut self) {
        self.words.clear();
    }
}

/// Where DCS-BIOS ends every update: `MetadataEnd`, the update counter in the
/// low byte and the skip counter in the high byte. The Arduino library hands
/// a sketch its new values when this word arrives, so a frame without it may
/// never reach the lamps.
pub const END_OF_UPDATE: u16 = 0xfffe;

/// The export stream written instead of read: what a board running a
/// DCS-BIOS sketch is sent in DCS-BIOS's place.
///
/// The board only listens to the addresses it was built for, and several
/// controls often share one word, each under its own mask, so a write is
/// made into a copy of the word and the whole word is sent. Setting one lamp
/// therefore never clears its neighbours. Only words this image was given are
/// ever sent: unlike the real stream, nothing else at those addresses (another
/// aircraft's controls in the same space) reaches the board.
#[derive(Debug, Default)]
pub struct Image {
    words: std::collections::BTreeMap<u16, u16>,
    dirty: std::collections::BTreeSet<u16>,
    counter: u8,
}

impl Image {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing has been set yet, so there is nothing to send.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Put `value` into the field `mask` and `shift` describe at `address`,
    /// as the catalogue gives them, reporting whether the word changed. A
    /// value wider than the field is cut to fit, as DCS-BIOS would; a shift
    /// past the word writes nothing.
    pub fn set(&mut self, address: u16, mask: u16, shift: u8, value: u16) -> bool {
        let field = value.checked_shl(u32::from(shift)).unwrap_or(0) & mask;
        let old = self.words.get(&address).copied();
        let word = (old.unwrap_or(0) & !mask) | field;
        self.words.insert(address, word);
        let changed = old != Some(word);
        if changed {
            self.dirty.insert(address);
        }
        changed
    }

    /// A frame carrying every word that changed since the last one, or `None`
    /// when nothing did.
    pub fn frame(&mut self) -> Option<Vec<u8>> {
        if self.dirty.is_empty() {
            return None;
        }
        let dirty = std::mem::take(&mut self.dirty);
        Some(self.encode(dirty.into_iter()))
    }

    /// A frame carrying every word held, changed or not: a board that was
    /// reset, or missed a frame, has everything again from this one. DCS-BIOS
    /// gets there too, but only two words a frame.
    pub fn frame_all(&mut self) -> Vec<u8> {
        self.dirty.clear();
        let all: Vec<u16> = self.words.keys().copied().collect();
        self.encode(all.into_iter())
    }

    /// Sync, the words given as runs of consecutive addresses, then the end
    /// of update.
    fn encode(&mut self, addresses: impl Iterator<Item = u16>) -> Vec<u8> {
        let mut out = vec![SYNC_BYTE; SYNC_RUN as usize];
        let mut run: Vec<u16> = Vec::new();
        let flush = |run: &mut Vec<u16>, out: &mut Vec<u8>| {
            if let Some(&first) = run.first() {
                out.extend_from_slice(&first.to_le_bytes());
                out.extend_from_slice(&(run.len() as u16 * 2).to_le_bytes());
                for a in run.drain(..) {
                    out.extend_from_slice(&self.words[&a].to_le_bytes());
                }
            }
        };
        for a in addresses {
            if run.last().is_some_and(|&l| l.wrapping_add(2) != a) {
                flush(&mut run, &mut out);
            }
            run.push(a);
        }
        flush(&mut run, &mut out);
        self.counter = self.counter.wrapping_add(1);
        out.extend_from_slice(&END_OF_UPDATE.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&u16::from(self.counter).to_le_bytes());
        out
    }
}

/// UDP multicast listener for the export stream, and optionally for the
/// sources' stream beside it.
pub struct Listener {
    socket: UdpSocket,
    decoder: Decoder,
    buf: Vec<u8>,
    sources: Option<UdpSocket>,
}

impl Listener {
    /// Join the DCS-BIOS multicast group on the given interface
    /// (`Ipv4Addr::UNSPECIFIED` for the default route).
    pub fn bind(interface: Ipv4Addr) -> io::Result<Self> {
        // SO_REUSEADDR before bind, which `std::net::UdpSocket` cannot express
        // because it binds on construction.
        //
        // Without it exactly one process on the machine can read the export
        // stream, so `dcs-signal run` and `dcs-signal listen` cannot be used together and
        // neither can coexist with any other DCS-BIOS client. Multicast is a
        // broadcast medium and every listener gets its own copy, so sharing the
        // port is the intended arrangement rather than a workaround.
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SockProtocol::UDP))?;
        socket.set_reuse_address(true)?;
        socket.bind(&SockAddr::from(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            MULTICAST_PORT,
        )))?;
        let socket: UdpSocket = socket.into();
        socket.join_multicast_v4(&MULTICAST_GROUP, &interface)?;
        Ok(Listener {
            socket,
            decoder: Decoder::new(),
            buf: vec![0u8; 8192],
            sources: None,
        })
    }

    /// Also read the sources' frames on `127.0.0.1:16540`, as writes into the
    /// same address space.
    ///
    /// Bound without `SO_REUSEADDR`, unlike the multicast socket. A unicast
    /// datagram reaches only one of the sockets sharing a port, so a second
    /// reader would quietly take lines from the first. Refusing the second is
    /// the better failure: the converter that holds the port keeps every line,
    /// and the one refused can say so.
    pub fn read_sources(&mut self) -> io::Result<()> {
        self.read_sources_at(SOURCES_PORT)
    }

    /// [`Listener::read_sources`] on another port, so a test never feeds a
    /// converter running on the same machine.
    fn read_sources_at(&mut self, port: u16) -> io::Result<()> {
        let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))?;
        socket.set_nonblocking(true)?;
        self.sources = Some(socket);
        Ok(())
    }

    pub fn set_read_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        self.socket.set_read_timeout(timeout)
    }

    /// Receive one DCS-BIOS datagram, or wait out the timeout, then take
    /// whatever the sources sent meanwhile, and append the writes they carried.
    ///
    /// The sources are read without waiting, after DCS-BIOS's stream, which
    /// arrives 30 times a second while a mission runs. A source line therefore
    /// lands within one frame or one read timeout. A timeout with source writes
    /// in hand is returned as a receive, so they are applied at once.
    pub fn recv(&mut self, out: &mut Vec<Write>) -> io::Result<usize> {
        let before = out.len();
        let bios = self.recv_bios(out);
        self.drain_sources(out);
        match bios {
            Err(e)
                if out.len() == before
                    || !matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
            {
                Err(e)
            }
            _ => Ok(out.len() - before),
        }
    }

    /// Every datagram waiting on the sources' port, up to a limit.
    ///
    /// Each datagram is a whole frame starting with the sync, so each gets a
    /// fresh decoder: a string ending in `U` cannot run into the next
    /// datagram's sync and misplace it. A read error ends the drain and is
    /// not passed on; the next receive tries again.
    fn drain_sources(&mut self, out: &mut Vec<Write>) {
        let Some(socket) = &self.sources else {
            return;
        };
        for _ in 0..SOURCES_PER_RECV {
            match socket.recv(&mut self.buf) {
                Ok(n) => Decoder::new().push_slice(&self.buf[..n], out),
                Err(_) => break,
            }
        }
    }

    fn recv_bios(&mut self, out: &mut Vec<Write>) -> io::Result<usize> {
        let n = match self.socket.recv(&mut self.buf) {
            Ok(n) => n,
            // socket2 opens overlapped sockets on Windows, and a read timeout
            // on one now and then comes back as WSA_IO_PENDING instead of
            // WSAETIMEDOUT. Nothing is lost and the next recv works, so it is
            // reported as the timeout it is rather than ending the run.
            #[cfg(windows)]
            Err(e) if e.raw_os_error() == Some(997) => {
                return Err(io::Error::new(io::ErrorKind::TimedOut, e));
            }
            Err(e) => return Err(e),
        };
        let before = out.len();
        let buf = std::mem::take(&mut self.buf);
        self.decoder.push_slice(&buf[..n], out);
        self.buf = buf;
        Ok(out.len() - before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &[u8]) -> Vec<Write> {
        let mut d = Decoder::new();
        let mut out = Vec::new();
        d.push_slice(bytes, &mut out);
        out
    }

    #[test]
    fn decodes_a_single_write() {
        // sync, address 0x2af8, 2 bytes, value 0x0001
        let bytes = [0x55, 0x55, 0x55, 0x55, 0xf8, 0x2a, 0x02, 0x00, 0x01, 0x00];
        assert_eq!(
            decode(&bytes),
            vec![Write {
                address: 0x2af8,
                value: 1
            }]
        );
    }

    #[test]
    fn decodes_a_run_of_consecutive_words() {
        // one write access of 4 bytes covers two consecutive addresses
        let bytes = [
            0x55, 0x55, 0x55, 0x55, 0x00, 0x10, 0x04, 0x00, 0xaa, 0xbb, 0xcc, 0xdd,
        ];
        assert_eq!(
            decode(&bytes),
            vec![
                Write {
                    address: 0x1000,
                    value: 0xbbaa
                },
                Write {
                    address: 0x1002,
                    value: 0xddcc
                },
            ]
        );
    }

    #[test]
    fn resyncs_mid_stream() {
        // garbage, then a sync and a valid write
        let bytes = [
            0x12, 0x34, 0x56, 0x55, 0x55, 0x55, 0x55, 0xf8, 0x2a, 0x02, 0x00, 0x07, 0x00,
        ];
        assert_eq!(
            decode(&bytes),
            vec![Write {
                address: 0x2af8,
                value: 7
            }]
        );
    }

    #[test]
    fn apply_reports_whether_the_word_moved() {
        // The export stream re-sends unchanged words constantly, and the engine
        // uses this to tell a real change from a resend. Getting
        // it wrong the optimistic way would freeze lamps on a genuine change.
        let mut state = BiosState::new();
        let w = Write {
            address: 100,
            value: 7,
        };
        assert!(state.apply(w), "first sighting of an address is a change");
        assert!(!state.apply(w), "the same value again is not a change");
        assert!(
            state.apply(Write {
                address: 100,
                value: 8,
            }),
            "a different value is a change"
        );
        assert!(
            state.apply(w),
            "and moving back to an earlier value is a change too"
        );
    }

    #[test]
    fn extracts_masked_signal() {
        let mut state = BiosState::new();
        // AH-64D PLT_GROUND_OVERRIDE_BTN: mask 0x4000, shift 14
        state.apply(Write {
            address: 34548,
            value: 0x4000,
        });
        assert_eq!(state.value(34548, 0x4000, 14), Some(1));
        state.apply(Write {
            address: 34548,
            value: 0x0000,
        });
        assert_eq!(state.value(34548, 0x4000, 14), Some(0));
    }

    #[test]
    fn unknown_address_reads_none() {
        let state = BiosState::new();
        assert_eq!(state.value(0x1234, 0xffff, 0), None);
    }

    /// Write an ASCII field the way DCS-BIOS packs one: two bytes per word,
    /// low byte first.
    fn put_text(state: &mut BiosState, address: u16, s: &[u8]) {
        for (i, pair) in s.chunks(2).enumerate() {
            let lo = pair[0] as u16;
            let hi = *pair.get(1).unwrap_or(&0) as u16;
            state.apply(Write {
                address: address + (i as u16) * 2,
                value: lo | (hi << 8),
            });
        }
    }

    #[test]
    fn text_keeps_the_padding_that_string_removes() {
        let mut state = BiosState::new();
        // A Hornet UFC scratchpad holding "3", right aligned in its window.
        put_text(&mut state, 0x7446, b"       3");
        assert_eq!(state.text(0x7446, 8), Some("       3".to_string()));
        // `string` is for names, and would put the digit in the leftmost cell.
        assert_eq!(
            state.string(0x7446, 8),
            Some("       3".trim_end().to_string())
        );
    }

    #[test]
    fn text_reads_a_blanked_field_as_blank_not_absent() {
        let mut state = BiosState::new();
        put_text(&mut state, 0x7446, b"    ");
        // Distinguishing "the field is empty" from "the field has not arrived"
        // is the difference between clearing a display cell and leaving it lit.
        assert_eq!(state.text(0x7446, 4), Some("    ".to_string()));
        assert_eq!(state.text(0x9999, 4), None);
    }

    #[test]
    fn text_treats_nul_as_a_blank_rather_than_an_end() {
        let mut state = BiosState::new();
        put_text(&mut state, 0x7446, b"AB\0\0EF");
        // Truncating here would shorten the field and shift everything after
        // the hole into the wrong cell.
        assert_eq!(state.text(0x7446, 6), Some("AB  EF".to_string()));
        assert_eq!(state.string(0x7446, 6), Some("AB".to_string()));
    }

    #[test]
    fn a_shift_past_the_word_reads_zero_rather_than_panicking() {
        // The Mi-24P catalogue's wiper selectors, as DCS-BIOS ships them.
        // Learn mode reads every signal in a module, so one of these took the
        // editor down the moment the Hind's stream arrived.
        let mut state = BiosState::new();
        state.apply(Write {
            address: 26624,
            value: 0xffff,
        });
        assert_eq!(state.value(26624, 0, 16), Some(0));
        assert_eq!(state.value(26624, 0xffff, 200), Some(0));
    }

    #[test]
    fn text_reads_a_cdu_symbol_as_its_own_character() {
        let mut state = BiosState::new();
        // What the A-10C module's cdu_replace_map sends for an arrow each way
        // and a box. Each is one byte, so one cell, and each must survive
        // distinct: as UTF-8 all three are the same replacement character.
        put_text(&mut state, 0x11c0, b"\xabWP\xbb \xa1");
        assert_eq!(
            state.text(0x11c0, 6),
            Some("\u{ab}WP\u{bb} \u{a1}".to_string())
        );
    }

    #[test]
    fn an_image_frame_decodes_to_its_word_then_the_end_of_update() {
        // FA-18C CONSOLES_DIMMER, the word the Hornet Sim Shop backlight reads.
        let mut image = Image::new();
        assert!(image.set(0x7544, 0xffff, 0, 40000));
        let frame = image.frame().expect("a changed word makes a frame");
        assert_eq!(&frame[..4], &[0x55; 4]);
        assert_eq!(
            decode(&frame),
            vec![
                Write {
                    address: 0x7544,
                    value: 40000
                },
                Write {
                    address: END_OF_UPDATE,
                    value: 1
                },
            ]
        );
        assert_eq!(image.frame(), None, "nothing changed since");
    }

    #[test]
    fn an_image_keeps_the_other_fields_of_a_shared_word() {
        // Two lamps in one word: lighting the second must not put out the first.
        let mut image = Image::new();
        image.set(0x7408, 0x0008, 3, 1);
        image.set(0x7408, 0x0010, 4, 1);
        image.set(0x7408, 0x0008, 3, 0);
        let writes = decode(&image.frame().unwrap());
        assert_eq!(
            writes[0],
            Write {
                address: 0x7408,
                value: 0x0010
            }
        );
        assert!(!image.set(0x7408, 0x0010, 4, 1), "same value, no change");
        assert!(!image.set(0x7408, 0x0010, 4, 3), "cut to the field's width");
    }

    #[test]
    fn an_image_sends_consecutive_words_as_one_run_and_gaps_as_two() {
        let mut image = Image::new();
        image.set(0x1000, 0xffff, 0, 1);
        image.set(0x1002, 0xffff, 0, 2);
        image.set(0x2000, 0xffff, 0, 3);
        let frame = image.frame_all();
        // sync, run of two (4+4 bytes data), run of one, end of update
        assert_eq!(frame.len(), 4 + (4 + 4) + (4 + 2) + (4 + 2));
        let writes = decode(&frame);
        assert_eq!(
            writes
                .iter()
                .map(|w| (w.address, w.value))
                .collect::<Vec<_>>(),
            vec![(0x1000, 1), (0x1002, 2), (0x2000, 3), (END_OF_UPDATE, 1)]
        );
        // The counter moves each frame, as DCS-BIOS's does.
        assert_eq!(decode(&image.frame_all()).last().unwrap().value, 2);
    }

    #[test]
    fn a_partly_arrived_field_reads_none() {
        let mut state = BiosState::new();
        // Four characters wanted, one word present.
        put_text(&mut state, 0x7446, b"AB");
        assert_eq!(state.text(0x7446, 4), None);
        put_text(&mut state, 0x7448, b"CD");
        assert_eq!(state.text(0x7446, 4), Some("ABCD".to_string()));
    }

    /// A free loopback port, found by binding to 0 and letting it go.
    fn free_port() -> u16 {
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port()
    }

    #[test]
    fn a_source_frame_arrives_beside_the_dcs_bios_stream() {
        let port = free_port();
        let mut listener = Listener::bind(Ipv4Addr::UNSPECIFIED).unwrap();
        listener.read_sources_at(port).unwrap();
        listener
            .set_read_timeout(Some(std::time::Duration::from_millis(20)))
            .unwrap();
        // Two datagrams: the first ends in "UU", which a shared decoder would
        // run into the second's sync and read as an address.
        let send = UdpSocket::bind("127.0.0.1:0").unwrap();
        let first = [0x55, 0x55, 0x55, 0x55, 0x00, 0xF0, 0x02, 0x00, b'U', b'U'];
        let second = [0x55, 0x55, 0x55, 0x55, 0x1A, 0xF0, 0x02, 0x00, b'i', b' '];
        send.send_to(&first, ("127.0.0.1", port)).unwrap();
        send.send_to(&second, ("127.0.0.1", port)).unwrap();

        // A running DCS may add its own writes, so only ours are looked for.
        let mut writes = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let ours = |w: &Vec<Write>| w.iter().filter(|w| w.address >= 0xF000).count();
        while ours(&writes) < 2 && std::time::Instant::now() < deadline {
            let _ = listener.recv(&mut writes);
        }
        let got: Vec<Write> = writes.into_iter().filter(|w| w.address >= 0xF000).collect();
        assert_eq!(
            got,
            [
                Write {
                    address: 0xF000,
                    value: 0x5555
                },
                Write {
                    address: 0xF01A,
                    value: u16::from_le_bytes(*b"i ")
                },
            ]
        );
    }

    #[test]
    fn a_second_reader_of_the_sources_port_is_refused() {
        let port = free_port();
        let mut first = Listener::bind(Ipv4Addr::UNSPECIFIED).unwrap();
        first.read_sources_at(port).unwrap();
        let mut second = Listener::bind(Ipv4Addr::UNSPECIFIED).unwrap();
        assert!(second.read_sources_at(port).is_err());
    }
}
