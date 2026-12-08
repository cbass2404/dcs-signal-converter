//! Devices the user adds that this release does not ship: boards running a
//! stock DCS-BIOS Arduino sketch ([`sketch`]) and VIRPIL Controls devices
//! ([`virpil`]). What the daemon and the editor share about finding one and
//! describing it.
//!
//! Nothing here opens a port or a device. Which may be opened, and when, is
//! the caller's business, because a serial port can belong to anything.

pub mod sketch;
pub mod virpil;

/// A key from a name: each part reduced to letters, digits and underscores,
/// joined by underscores, empty parts left out. `"Hornet Sim Shop UFC"` is
/// `Hornet_Sim_Shop_UFC`, so the same name makes the same key on every PC.
pub(crate) fn key(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}
