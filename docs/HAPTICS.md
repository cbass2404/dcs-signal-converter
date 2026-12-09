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
| `aoa` | `LoGetAngleOfAttack()` | degrees |
| `vy` | `LoGetVerticalVelocity()` | m/s |
| `ax` `ay` `az` | `LoGetAccelerationUnits()` | g |
| `gear` | `LoGetMechInfo().gear.value` | 0 up to 1 down |
| `rodl` `rodr` `rodn` | the gear struts' `rod` | compression, 0 in the air |
| `sb` | `LoGetMechInfo().speedbrakes.value` | 0 to 1 |
| `elev` `elevon` `rudder` | `controlsurfaces` elevator, eleron, rudder, left side | as SimAppPro reads them |
| `shells` | `LoGetPayloadInfo().Cannon.shells` | rounds left |
| `stores` | the `count` of every station, added up | stores left |

A field DCS does not give for this aircraft, or gives as NaN, is left out,
never sent as 0: no cannon is not an empty cannon.

**Flown 2026-12-09** in the F-16C with the script installed and every line
logged: runway, takeoff, gear up, speedbrake, a cannon burst, one store
released, steady AoA, a pause, landing. AoA is in degrees (3 to 16 in
flight). The nose strut is at `gear.nose`, as the export docs place it;
SimAppPro reads `gear.main.nose`, which does not exist, so its effects never
see the nose strut. The script still falls back to that path for a module
that might use it. At touchdown the main struts went from 0 first, the nose
after. The cannon dropped 2 rounds a line, 510 to 482 in a quarter second.
Nothing came during the pause. Lines arrived every 22 ms (median): one goes
out on the first frame after each 20 ms tick.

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

## Logs

Haptics keeps its own logs, out of `dcs-signal.log`, by that log's rules:
this session's file and the one before it as `.bak`, and a cap past which
the session rolls over into the same pair, so nothing grows without end.

| File | Written by | Cap |
|---|---|---|
| `Saved Games\DCS\Logs\dsc-haptics.log` | the script: start, stop, each distinct error once; in debug mode, every field's changes too | 10 MB |
| `dcs-signal-haptics.log`, beside `dcs-signal.log` | the converter: grips found, the box, the profile loaded, lines starting and stopping, effects firing (one line a second each, as the main log throttles gauges) | 10 MB |

**Debug mode** is an empty file named `debug` in the script's folder,
`Scripts\DSC-Haptics`, looked for at each mission start. It logs every
field's changes the way the main log does its signals: a field's first value
when it arrives, then at most one line a second with the latest value and how
many changes it stands for. Off by default, because the converter's own log
already says what arrived; it is for checking the script without the
converter.

A session is one mission for the script, which DCS loads afresh with
`Export.lua` each time, and one run for the converter. The main log says
only whether haptics is on and where its log is. The converter's file is
written by a second instance of the main log's writer, not a copy of it.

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
