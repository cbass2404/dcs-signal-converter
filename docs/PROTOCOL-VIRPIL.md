# VIRPIL Controls devices

The LED channel on VIRPIL devices, measured 2026-12-08 on a VPC Rotor TCS
Plus base with the Dual SF (AH-64) collective grip. Everything here was seen
on the wire with USBPcap or on the hardware; nothing is inferred. The
`virpil` backend in `crates/dsc-cli/src/panels/virpil.rs` drives it, for
devices the user adds; see [How the converter drives it](#how-the-converter-drives-it).

## Identity

| Device             | VID      | PID      | Product string         |
| ------------------ | -------- | -------- | ---------------------- |
| VPC Rotor TCS Plus | `0x3344` | `0x832E` | `L-VPC Rotor TCS PLUS` |

The manufacturer string carries the firmware date: `VIRPIL Controls
20261027` on this unit. A grip has no USB identity of its own; its lamps are
addressed through the base it is plugged into.

The unit reports a USB serial number, `080B2200` on this one. Windows names
the composite device `USB\VID_3344&PID_832E\080B2200`, which it does only
for a device with a serial of its own, and hidapi reads the same string from
the LED interface.

The device is a composite of two HID interfaces:

- **Interface 0**, usage page `0x01` usage `0x04`: the joystick. Input report
  `0x0B`, four 16-bit axes and 46 buttons. Nothing to write.
- **Interface 1**, usage page `0xFF00` usage `0x01`: the vendor channel. It
  declares four Feature reports and **no Output item**: `0x02` (36 bytes),
  `0x03` (208), `0x04` (19) and `0xFF` (130). Only `0x02` is used for LEDs.

Because neither interface declares an Output item, `declares_output` in
`wctrl-hid` says no to both. The command interface is the one on usage page
`0xFF00`.

## The LED command

One SetFeature of report `0x02`, 37 bytes with the id. The device acks each
in about 1.2 ms.

| Byte  | Meaning                                          |
| ----- | ------------------------------------------------ |
| 0     | `02`, the report id                              |
| 1     | the board, below                                 |
| 2-4   | `00`                                             |
| 5-24  | LEDs 1 to 20 of that board, one colour byte each |
| 25-36 | `00`                                             |

| Board | What it addresses                                                 |
| ----- | ----------------------------------------------------------------- |
| `64`  | reset: every LED back to the colours saved in the VPC profile     |
| `66`  | on-board: the board on the USB cable                              |
| `67`  | slave: an add-board plugged into it, here the grip                |
| `68`  | extra: seen from the vendor tool, nothing on this unit answers it |

A colour byte is `1 0 bb gg rr`: two bits per channel, so four levels each
(off and three steps), and bit 7 set.

- `00` (bit 7 clear) leaves that LED as it is. A write can change one lamp
  without knowing the others.
- `80` turns the LED off.
- `83` red, `8C` green, `B0` blue, `BF` white.

**Writes are volatile.** Unplugging the base brings back the VPC profile's
colours, and so does a reset report. Nothing is written to the device's
saved configuration, so writing at signal rate is safe, and a clean exit
can hand the lamps back to the user's own colours with one reset rather than
turning them dark.

The reset was seen bringing back both kinds of profile: the grip's saved
green, and later, with the profile's colours set to none, every LED dark.
A profile set to none is how a user keeps the lamps off when nothing is
driving them, and the reset honours it.

## The Dual SF (AH-64) grip

The VPC Configuration Tool's OUT/LED page lists it as `Slave1 = [AH64] VPC
Dual-SF Grip` with positions 01-10 marked, but only eight have a lamp. Each
was found by giving it its own colour:

| LED | Lights                                               |
| --- | ---------------------------------------------------- |
| 1   | ND / RESET / NU                                      |
| 2   | TADS / PNVS                                          |
| 3   | B/S and PLRT                                         |
| 4   | ON / OFF / STOW toggle and the EXT / L / R / RET hat |
| 5   | nothing                                              |
| 6   | HMD / FCR / LINK / TADS hat                          |
| 7   | CURSOR                                               |
| 8   | RTM / RMAP / ATM / TRM hat                           |
| 9   | N / W / M hat                                        |
| 10  | nothing                                              |

Each LED lights both its ring and the printed labels around it. The base
itself has no lamps; its on-board positions are empty.

## Firmware logic that also drives LEDs

The OUT/LED page has a "Simple LED's indication" section, where the firmware
lights an LED from device state such as a button. All twelve slots are
disabled on this unit. A user who enables one has the firmware writing a lamp
this program also writes.

## How this was found

The VPC Software Suite installs `tools\VPC_LED_Control.exe`, run as
`VPC_LED_Control.exe 3344 832E <id> RR GG BB` with each colour one of `00`,
`40`, `80`, `FF`. Running it for every id from 0 to 54 under USBPcap gave the
whole layout: id 0 is the reset, 1-20 the on-board LEDs, 21-40 the slave LEDs,
41 on the extra board. Its colour arguments map to the four levels, so `FF 00
00` sends `83`.

## How the converter drives it

Built 2026-12-08, not yet flown. What was decided, and why.

**Every VIRPIL device is one the user adds**, in User Devices, the way a
DCS-BIOS sketch board is, and none ships in `data/devices`. Three things made
that the answer. Two control panels of one model share a PID and a product
string, so a shipped entry could not tell them apart. A base takes whichever
grip is fitted, and nothing seen so far tells the host which. And nobody here
owns the whole range, so the user has to be able to describe a device nobody
has measured. Dropped: a shipped entry per base and grip, with a second grip
a second entry on the same PID; grips as shipped data of their own, picked
in settings; and presets that prefill a unit. Cory chose no presets, so even
the measured grip is added by hand, which is how the flow gets tested.

**Found by serial number.** The serial decides, whatever the PID is now,
because the PID is probably not fixed per model: ViLA, a VIRPIL LED tool by
the author of Virpil-Communicator, documents pairs such as `825B` and `025B`
for one control panel, and this unit's product string starts `L-`, which
looks like a left/right setting. Neither is checked yet. A device with no
serial number is found only while it is the one device of its PID.

**A unit is an inventory entry.** Each board in use is a part whose id is
the board byte (`0x66`, `0x67`, `0x68`), and each light's index is its LED
number, 1 to 20, so the backend reads where to write straight off the lamp.
Every light is a dimmer; the user marks which are backlights.

**Colour per light**, saved as `RRGGBB` with each byte `00`, `40`, `80` or
`FF` as VIRPIL's own tool takes them, and green when none is given: the
colour of most panels that are not RGB-lit. The brightness the engine sends
picks a step, 0 off and then thirds of the range for dim, medium and full,
and each channel's level is scaled to that step, rounding up. Rounding up
keeps a faint colour lit at dim. The cost is that four levels cannot hold
every hue dimmed: amber (`FF8000`) at medium rounds red and green to the
same level.

**Writes.** A pass's changes collect into one report per board in `flush`,
holding only the LEDs that changed, since `00` leaves the rest alone. A
value the LED already shows is not sent again. Writes are volatile, so there
is no settling as the Total Controls backend has, and no periodic resend.

**Exit by reset.** When the converter stops it sends the reset report, so
the user gets back the colours saved in VPC rather than a dark grip.
Dropped: leaving every lamp off, as the other panels do.

ViLA resets every device when it starts. We do not: until the first write
the lamps still show the VPC colours, so there is nothing to put back.

The board values and the colour packing first came from the README of
Virpil-Communicator (charliefoxtwo, GPL-3.0), which describes firmware 20210102. It was used only as a lead for the capture; no code or files come
from it. Two things it says no longer hold on 20261027: its report is 38
bytes ending in `F0`, and byte 2 carries a command id. On the wire byte 2 is
`00`, and the report is 37 bytes.
