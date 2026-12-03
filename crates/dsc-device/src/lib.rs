//! Boards the user adds that this release does not ship: for now, boards
//! running a stock DCS-BIOS Arduino sketch ([`sketch`]). What the daemon and
//! the editor share about finding one and describing it.
//!
//! Nothing here opens a port. Which ports may be opened, and when, is the
//! caller's business, because a serial port can belong to anything.

pub mod sketch;
