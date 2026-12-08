# VIRPIL Controls devices

The LED channel on VIRPIL devices, measured 2026-12-08 on a VPC Rotor TCS
Plus base with the Dual SF (AH-64) collective grip. Everything here was seen
on the wire with USBPcap or on the hardware; nothing is inferred. No backend
drives it yet.

## Identity

| Device               | VID      | PID      | Product string         |
| -------------------- | -------- | -------- | ---------------------- |
| VPC Rotor TCS Plus   | `0x3344` | `0x832E` | `L-VPC Rotor TCS PLUS` |

The manufacturer string carries the firmware date: `VIRPIL Controls
20261027` on this unit. A grip has no USB identity of its own; its lamps are
addressed through the base it is plugged into.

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

| Byte  | Meaning                                         |
| ----- | ----------------------------------------------- |
| 0     | `02`, the report id                             |
| 1     | the board, below                                |
| 2-4   | `00`                                            |
| 5-24  | LEDs 1 to 20 of that board, one colour byte each |
| 25-36 | `00`                                            |

| Board | What it addresses                                                   |
| ----- | ------------------------------------------------------------------- |
| `64`  | reset: every LED back to the colours saved in the VPC profile       |
| `66`  | on-board: the board on the USB cable                                |
| `67`  | slave: an add-board plugged into it, here the grip                  |
| `68`  | extra: seen from the vendor tool, nothing on this unit answers it   |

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

## The Dual SF (AH-64) grip

The VPC Configuration Tool's OUT/LED page lists it as `Slave1 = [AH64] VPC
Dual-SF Grip` with positions 01-10 marked, but only eight have a lamp. Each
was found by giving it its own colour:

| LED | Lights                                              |
| --- | --------------------------------------------------- |
| 1   | ND / RESET / NU                                     |
| 2   | TADS / PNVS                                         |
| 3   | B/S and PLRT                                        |
| 4   | ON / OFF / STOW toggle and the EXT / L / R / RET hat |
| 5   | nothing                                             |
| 6   | HMD / FCR / LINK / TADS hat                         |
| 7   | CURSOR                                              |
| 8   | RTM / RMAP / ATM / TRM hat                          |
| 9   | N / W / M hat                                       |
| 10  | nothing                                             |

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

The board values and the colour packing first came from the README of
Virpil-Communicator (charliefoxtwo, GPL-3.0), which describes firmware
20210102. It was used only as a lead for the capture; no code or files come
from it. Two things it says no longer hold on 20261027: its report is 38
bytes ending in `F0`, and byte 2 carries a command id. On the wire byte 2 is
`00`, and the report is 37 bytes.
