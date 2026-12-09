# Throttle grip haptics

Some WinWing throttle grips have a vibration motor. SimAppPro drives it from
how the aircraft is flying: gear in transit, touchdown, cannon, weapon
release, speedbrakes, AoA and more. The converter drives it the same way, so
SimAppPro can stay closed (#193). The motor command itself is in
[PROTOCOL-WINCTRL.md](PROTOCOL-WINCTRL.md), under "Throttle grip motors".

## Flight data

DCS-BIOS exports a cockpit's switches and lamps, not the flight model, so an
optional script reads it from DCS's export functions. This is the one place
the converter reads anything but DCS-BIOS, and only for users who install
the script. Lamps and screens stay on DCS-BIOS.

| What   | Where |
|---|---|
| Script | `Saved Games\DCS\Scripts\DSC-Haptics\dsc-haptics.lua`, from `tools/haptics` |
| Export.lua | its own line, `pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Haptics\dsc-haptics.lua]]); end,nil)` |
| Wire | one line of text per datagram, UDP to `127.0.0.1:16541` |
| Rate | one line every 20 ms of sim time |
| Test | `python tools/haptics_test.py`, under DCS's own Lua |

A line is the header, the format's version, the sim time, then `key=value`
fields separated by single spaces:

```
dsc-haptics 1 t=812.340 tas=142.30 aoa=0.0840 vy=-2.10 ax=0.010 ay=1.020 az=-0.003 gear=1.000 rodl=0.200 rodr=0.250 rodn=0.100 sb=0.500 elev=0.100 elevon=-0.050 rudder=0.000 shells=510 stores=3
```

| Key | From | As DCS gives it |
|---|---|---|
| `t` | `LoGetModelTime()` | seconds |
| `tas` | `LoGetTrueAirSpeed()` | m/s |
| `aoa` | `LoGetAngleOfAttack()` | unconverted; units to confirm in flight |
| `vy` | `LoGetVerticalVelocity()` | m/s |
| `ax` `ay` `az` | `LoGetAccelerationUnits()` | g |
| `gear` | `LoGetMechInfo().gear.value` | 0 up to 1 down |
| `rodl` `rodr` `rodn` | the gear struts' `rod` | compression, 0 in the air |
| `sb` | `LoGetMechInfo().speedbrakes.value` | 0 to 1 |
| `elev` `elevon` `rudder` | `controlsurfaces` elevator, eleron, rudder, left side | as SimAppPro reads them |
| `shells` | `LoGetPayloadInfo().Cannon.shells` | rounds left |
| `stores` | the `count` of every station, added up | stores left |

A field DCS does not give for this aircraft, or gives as NaN, is left out,
never sent as 0: no cannon is not an empty cannon. The nose strut is read at
`gear.nose`, as the export docs place it, or at `gear.main.nose`, where
SimAppPro reads it. Which of the two DCS uses, and AoA's units, are checked
against a flight before the effects rely on them.

**Nothing is sent** while the mission is paused (sim time stands still),
without an aircraft (dead, spectating, between slots), or when the server
does not allow ownship export. The converter stops the motors when lines stop
coming. At mission end the script sends `dsc-haptics 1 stop`, so they stop at
once.

The inputs are every one SimAppPro's effects can read (its
`VibrationEffect_V1.5.js`), not only the ones its default profiles turn on,
so an effect a user turns on in SimAppPro works here too. `stores` stands in
for SimAppPro's whole station list: SimAppPro triggers weapon release on any
station's count or container changing, and a release lowers the total.

## Why it is shaped this way

- **Its own script and line,** not a hook inside the C-130J tool or DCS-BIOS,
  so it can be installed, skipped or removed alone, as
  [SOURCES.md](SOURCES.md) says of every tool.
- **Not a DCS-BIOS-shaped source.** A source's values become signals in the
  catalogue, which profiles can bind lamps to. Flight-model data is for the
  motors only, so it never reaches the catalogue, and "lamps stay on
  DCS-BIOS" holds.
- **Text, not DCS-BIOS frames.** Airspeed, AoA and the rest are fractions and
  can be negative. Text sends them as they are; DCS-BIOS's integers would
  need each one scaled and offset, and a decoder that knows every scale.
- **20 ms of sim time.** SimAppPro evaluates its effects every 20 ms, so a
  faster rate is thrown away, and DCS-BIOS's 30 a second would blur short
  effects such as a single cannon burst. Sim time, not wall time, so a pause
  stops the lines.
- **16541,** the next port up from the sources' 16540; 16539 is the
  converter's instance lock.
- **A version in every line,** so a converter older than the script ignores
  lines it cannot read, rather than reading them wrong.

Dropped:

- **A DCS-BIOS-shaped source on 16540**, for the catalogue reason above.
- **Reading through SimAppPro's own hook** (`Scripts\wwt\wwtExport.lua`). It
  is a relay that runs whatever Lua SimAppPro sends it, and SimAppPro uses
  the same hook to fight the converter for the panels.
- **Working out the effects in Lua.** The script only reads; the curves,
  triggers and SimAppPro's profiles are the converter's, where they can be
  tested against a capture.
