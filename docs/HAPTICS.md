# Grip haptics

Some WinWing throttle and stick grips have a vibration motor. SimAppPro drives it from
how the aircraft is flying: gear in transit, touchdown, cannon, weapon
release, speedbrakes, AoA and more. The converter drives it the same way, so
SimAppPro is not needed at all (#193). Profiles are edited in our own editor
(#220), and one made or downloaded in SimAppPro can be imported. The motor
command itself is in
[PROTOCOL-WINCTRL.md](PROTOCOL-WINCTRL.md), under "Throttle grip motors".

## Flight data

DCS-BIOS exports a cockpit's switches and lamps, not the flight model, so an
optional script reads it from DCS's export functions. This is the one place
the converter reads anything but DCS-BIOS, and only for users who install
the script. Lamps and screens stay on DCS-BIOS.

| What       | Where                                                                                                                               |
| ---------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Script     | `Saved Games\DCS\Scripts\DSC-Haptics\dsc-haptics.lua`, from `tools/haptics`                                                         |
| Export.lua | its own line, `pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Haptics\dsc-haptics.lua]]); end,nil)` |
| Wire       | one line of text per datagram, UDP to `127.0.0.1:16541`                                                                             |
| Rate       | one line every 20 ms of sim time                                                                                                    |
| Test       | `python tools/haptics_test.py`, under DCS's own Lua                                                                                 |

**The installer offers it** as "Throttle grip vibration", beside the C-130J
CNI-MU tool, on one page of optional DCS scripts. Ticked, setup copies
`tools/haptics` (shipped as `scripts\DSC-Haptics` in the install folder) into
`Scripts\DSC-Haptics` and shows the Export.lua line with a Copy button. It never
opens `Export.lua`, for the reasons [SOURCES.md](SOURCES.md) gives. Unticked or
uninstalled, the folder goes and the uninstaller shows the line to delete. The
answer is kept as `HapticsTool` beside `CniTool`, so an update asks with it
ticked. The folder is replaced whole on every install, so nothing of the user's
belongs in it; saved profiles are kept in the data folder (see "Editing").

A line is the header, the format's version, the sim time, then `key=value`
fields separated by single spaces:

```
dsc-haptics 1 t=812.340 tas=142.30 aoa=0.0840 vy=-2.10 ax=0.010 ay=1.020 az=-0.003 gear=1.000 rodl=0.200 rodr=0.250 rodn=0.100 sb=0.500 elev=0.100 elevon=-0.050 rudder=0.000 shells=510 stores=3
```

| Key                      | From                                                  | As DCS gives it           |
| ------------------------ | ----------------------------------------------------- | ------------------------- |
| `t`                      | `LoGetModelTime()`                                    | seconds                   |
| `tas`                    | `LoGetTrueAirSpeed()`                                 | m/s                       |
| `aoa`                    | `LoGetAngleOfAttack()`                                | degrees                   |
| `vy`                     | `LoGetVerticalVelocity()`                             | m/s                       |
| `ax` `ay` `az`           | `LoGetAccelerationUnits()`                            | g                         |
| `gear`                   | `LoGetMechInfo().gear.value`                          | 0 up to 1 down            |
| `rodl` `rodr` `rodn`     | the gear struts' `rod`                                | compression, 0 in the air |
| `sb`                     | `LoGetMechInfo().speedbrakes.value`                   | 0 to 1                    |
| `elev` `elevon` `rudder` | `controlsurfaces` elevator, eleron, rudder, left side | as SimAppPro reads them   |
| `shells`                 | `LoGetPayloadInfo().Cannon.shells`                    | rounds left               |
| `stores`                 | the `count` of every station, added up                | stores left               |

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

## Effects

What each profile key reads and when it plays, from SimAppPro's
`%APPDATA%\SimAppPro\ShakeEffect\effect\DCS\VibrationEffect_V1.5.js`
(`treeLeaf`, `directParam`, `indirectParam`) and `DCSShakeEffect.js`, in
terms of this script's fields. "×100" is SimAppPro's `scale`: the curve's
`x` or `c` is the field times 100.

| Key (`Leaf_…`)                                                     | Plays while / when                                    | `x`                             | `c`              |
| ------------------------------------------------------------------ | ----------------------------------------------------- | ------------------------------- | ---------------- |
| `gearInFlight`                                                     | `gear` > 0                                            | `gear` ×100                     | `tas`            |
| `gearTouchGorund` (sic)                                            | fires when any strut goes from 0 to not 0             | seconds since                   | -                |
| `fireCannonShells`                                                 | fires when `shells` drops and is not 0                | seconds since                   | -                |
| `payloadStations`                                                  | fires when the stores change (ours: `stores` changes) | seconds since                   | -                |
| `speedbrakes`                                                      | always                                                | `sb` ×100                       | `tas`            |
| `elevatorSurface`, `elevonSurface`, `rudderSurface`                | always                                                | `elev`, `elevon`, `rudder` ×100 | `tas`            |
| `xNormal…`, `yNormal…`, `zNormal…` `WithPayload` / `WithNoPayload` | `stores` > 0 / = 0                                    | `tas`                           | `ax`, `ay`, `az` |
| `angleOfAttackWithPayload` / `…WithNoPayload`                      | `stores` > 0 / = 0                                    | `aoa`                           | `tas`            |
| `rateOfAngleOfAttack…`                                             | `stores` > 0 / = 0                                    | AoA change per second           | `tas`            |
| `trueAirSpeed`                                                     | always                                                | `tas`                           | -                |
| `engineThrust`                                                     | always                                                | `ax`                            | -                |
| `verticalVelocity`                                                 | always                                                | `vy`                            | `tas`            |

- An effect plays only if `enable` is true in the profile.
- **Continuous** effects (those with an `x` input) give 0 while their
  condition is false. `x` is held to `xMin..xMax` and `c` to `cMin..cMax`
  before the curve.
- **Triggered** effects (no `x` input) run for `xMax - xMin` seconds from
  the moment they fire, `x` going from `xMin` to `xMax`; firing again
  restarts them. See "Curve model" for SimAppPro's flat-pulse bug, which the
  converter does not copy.
- A grip's strength is the largest of its effects at that moment, every 20 ms.
- A field missing from the line (no cannon, no stores) makes its condition
  false and its triggers never fire.
- SimAppPro's `rateOfAngleOfAttack` keeps its last value when AoA has not
  changed since the last tick.

## Our own effects

Added 2026-12-09 after the first F-15EX flight, which felt right but gave
nothing with the gear down and locked: SimAppPro's gear effect plays only in
transit, and none of its 21 effects says what the air is doing. The aim is
feedback on what the airframe is going through, kept gentle: nothing that
annoys over a long flight or shakes a rig loose. Each is in the default
profile in SimAppPro's shape, a curve with an input, so it is tuned the same
way; SimAppPro does not know them, and a user's own SimAppPro profile simply
lacks them.

| Key                  | Plays while                                          | `x`                         | Default                                                                 |
| -------------------- | ---------------------------------------------------- | --------------------------- | ----------------------------------------------------------------------- |
| `Leaf_dscGearBuffet` | gear > 0 and every strut DCS gives at 0 (in the air) | `tas`, m/s                  | 0 below 30 m/s, 6 at 60, 15 from 150; texture 0.5                       |
| `Leaf_dscTurbulence` | always                                               | `Indirect_dscTurbulence`, g | 0 below 0.03 g, 6 at 0.1, 14 at 0.25, 22 at 0.5, 25 from 1; texture 0.3 |

- **Gear buffet** stops at touchdown, where the touchdown effect takes over,
  and never plays on the ground. With no strut data at all it does not play:
  not known to be airborne.
- **Turbulence** is how far vertical G strays from what its recent level and
  trend predicted (0.15 s and 0.4 s), smoothed over 0.2 s. A steady turn and
  a smooth pull are predicted, so they are quiet but for a short bump as a
  pull starts and ends; chop is not, so it is felt, in any aircraft and
  configuration, the runway's bumps included. Dropped: the stray from a plain
  0.5 s average, which a 1 to 6 g pull over a second drove to full strength
  for its whole length.
- **`dscTexture`**, on any effect, 0 to 1: every 60 ms of sim time the
  effect keeps a random share of its strength between `1 - texture` and all
  of it, so it reads as buffet rather than a steady hum. Sixty milliseconds
  is about 16 changes a second, and few enough writes to keep the throttle
  free. The random numbers start from a fixed seed, so a replay feels the
  same.
- **Straight lines, not a polynomial.** Both curves have two identical rows,
  which takes the several-rows path (see "Curve model") and gives straight
  lines between the points; a single row is a degree-4 fit that can
  overshoot between them.
- **Strengths are low on purpose.** SimAppPro's touchdown peaks at 100 and
  its cannon at 78; these stay at or under 25, and the motor takes the
  strongest effect, never a sum, so they never stack.

**Flown in the UH-1H** 2026-12-09: quiet in cruise, felt only at high AoA
and high G (SimAppPro's AoA effect, up to 64 of 255). Neither gear buffet nor
touchdown ever played: the Huey seems to give no gear or skid data. Into
overspeed, turbulence peaked at 4 of 255, so its rotor vibration is not in
the vertical G the export gives, and there is no generic way to feel it.

Dropped, 2026-12-09: **an afterburner effect.** DCS's export functions
have no afterburner flag. Fuel flow (`LoGetEngineInfo().FuelConsumption`)
jumps in afterburner and could stand in for one, but its threshold differs
by aircraft, and getting it right for each is the per-aircraft tuning this
default avoids. Worth doing only if DCS ever exports a flag.

Settled strengths from made-up lines (motor byte, 0..255): steady 5 g 0;
light chop (0.05 g) 0; moderate chop (0.15 g) 10 to 16; rough air (0.4 g)
25 to 38; gear down at 70 m/s 9 to 18.

## Curve model

Each effect in a SimAppPro profile is `points.x` with one or more rows of
`v` (strength, 0..100), each row at a condition value `c`. SimAppPro hands
them to `ContinuousModelInit` / `ContinuousModelOperatoion` in its native
`WWTHID_JSAPI.node` (`degreeOfcurve: 4`). Found 2026-12-09 by loading that
module under SimAppPro's own Electron (`ELECTRON_RUN_AS_NODE=1`, no device
opened) and sampling it, first on made-up curves, then on all 21 effects of
the F-15EX handle profile, 7749 points:

- **One row:** a least-squares polynomial of degree 4 through the points,
  clamped to `vMin..vMax`. Matches to 1e-11.
- **Several rows:** straight lines between the points along `x`, and between
  the two rows either side along `c`. No polynomial at all. Matches to 1e-14.
- **`x` and `c`** are clamped to `xMin..xMax` and `cMin..cMax` by the caller;
  a `c` outside the rows is an error from the model.
- A row with fewer than 5 points (never seen in a shipped profile) is fitted
  some other way, and a multi-row curve's answer depends on the order its
  points are written in.

The converter's evaluator is `crates/dsc-haptics/src/curve.rs`. It matches
SimAppPro on every sample in `crates/dsc-haptics/tests/fixtures/curve_vectors.json`:
made-up curves (never WinWing's profiles) run through SimAppPro's module by
`tools/haptics_curve_vectors.js`, which says how to rerun it. Where
SimAppPro errors or depends on an accident, the converter does the sane
thing instead:

| Case                                                   | SimAppPro                    | Converter                          |
| ------------------------------------------------------ | ---------------------------- | ---------------------------------- |
| `x` past a multi-row curve's points, `c` past its rows | error; its loop then sends 0 | holds the end value                |
| multi-row points not in `x` order                      | depends on the order written | sorts by `x`                       |
| a row of fewer than 5 points                           | an odd fit                   | the polynomial through every point |

**Triggered effects play flat.** Touchdown, cannon and weapon release start
when their trigger fires and last `xMax - xMin` seconds, but SimAppPro's
`DCSShakeEffect.js` computes the position as `offset / duration / 1000` with
`duration` already in milliseconds, so `x` never leaves 0..0.001. The motor
holds the curve's value at 0 for the whole effect. The capture shows it: the
cannon curve starts at 78.0, `78.0 / 100 * 255 = 198.9`, and every cannon
burst is a flat run of 198.

**Strength to the motor** is `v / 100 * 255`, truncated to a byte.

**The converter plays the curve.** A triggered effect runs `x` from `xMin`
to `xMax` over its duration, as the profile draws it, not SimAppPro's flat
pulse. Decided 2026-12-09: a user who draws a curve gets that curve, and
SimAppPro's bug is not copied. The same profile therefore feels different
under the converter where a triggered curve is not flat.

## Profiles

Decided 2026-12-09:

- **The fixed-wing default, shipped as `data/haptics/fixed-wing.json`**
  (`default.json` until rotary came). It starts as
  WinWing's stock profile from SimAppPro 1.17.19, the one SimAppPro uses for
  every aircraft, copied unchanged but for formatting, and is tuned by feel on
  the F-15EX handles from there; git history has every change. Decided
  2026-12-09: these profiles are shared openly, imported and exported in
  SimAppPro, so starting from WinWing's is the shortest way to a default that
  already feels right. It has since gained effects and a texture key of our
  own (see "Our own effects"), so its schema is ours, a superset of
  SimAppPro's. Decided 2026-12-09: not listed in THIRD_PARTY_NOTICES.md;
  curves are tuning values, not proprietary, and the file is now our own
  format.
- **Custom: a profile saved in the editor.** Until 2026-12-26 it was any file
  the user pointed at, in SimAppPro's format. No longer offered, because a file
  elsewhere cannot be saved over, reset, deleted or told fixed wing from rotary.
  One chosen before still plays and still shows, until something else is chosen,
  and **Import this file** makes it a saved profile.
- **Two defaults, fixed wing and rotary.** Built 2026-12-09.
  `data/haptics/rotary.json` is the fixed-wing file with gear buffet's
  `enable` false and nothing else changed: most helicopters have fixed wheels
  that read as gear down all the time, which would hum through every flight.
  Decided 2026-12-26: they are tuned apart from here on, no longer kept in
  step. Helicopters fly much slower, so how strong an effect should be at a
  given speed differs between the two.
- **Rotary comes with gear buffet and without.** Decided 2026-12-26:
  `rotary-gear-buffet.json` is `rotary.json` with gear buffet's `enable` true,
  the same layout and the same effects, for helicopters whose gear retracts. A
  curve tuned in one is tuned in the other by hand.
- **One choice for the throttle and one for the stick, per aircraft
  profile:** Fixed wing, either Rotary, Custom or Off, the profile's `haptics` field
  (CONFIG.md, "Grip vibration"), **Grip vibration** in the throttle's and the
  stick's sections of the editor. Every throttle grip plays the throttle's.
  Off sends the motors nothing. A custom file that is gone or will not load
  plays fixed wing, said in the editor and in the haptics log. Decided
  2026-12-09: per profile rather than per grip, one control and one value
  for the shipped presets. Split in two 2026-12-26 (#220): the stick's is
  `stick` beside the throttle's, written only where it differs, so an older
  profile still plays its one choice on both. The converter takes the active profile's choice every
  pass, so a change saved in the editor is felt at once.
- **Shown for every throttle with a motor part,** plugged in or not, like
  every panel's settings. The issue asked for detected grips only, but the
  editor cannot ask the throttle which grips answer without talking to a
  device the converter owns.
- **What the shipped profiles choose.** Helicopters get Rotary without gear
  buffet, except the Mi-24P and the Ka-50, whose gear retracts: they get the one
  with it, which tells their pilot the gear is still down. They were on Fixed
  wing until 2026-12-26, when the two kinds came to be offered apart. Everything else, and any
  aircraft without a shipped profile (a community mod), gets Fixed wing; the
  user can switch it.
- **Fixed gear leaves gear buffet out of any profile.** Decided 2026-12-26:
  the eight shipped profiles that choose Rotary without gear buffet also say
  `fixed_gear`, as do the Christen Eagle II and the Edge 540, and the converter drops gear buffet for them whatever is chosen, so picking Fixed
  wing or an edited profile cannot make it hum all flight. In the aircraft
  profile rather than in the haptic profile, because it is true of the
  aircraft whichever curves it plays.
- **Any profile fits any aircraft and grip.** A profile names no aircraft or
  grip; its effects read the same flight data from every module. So a C-130J,
  a community mod or an F-16D can use one made for the F-16C, which SimAppPro
  has no way to do. The converter reads the file again when it changes, so a
  saved profile edited once reaches every aircraft that plays it.
- **Read only.** Nothing of SimAppPro's is written, ever.

Why two defaults and not one per aircraft: WinWing's stock profile is
byte-identical in all 66 of its aircraft folders, the helicopters included,
except the three P-47 variants (speedbrakes off). Effects an aircraft cannot
produce never fire, so a Huey needs no file of its own. Gear buffet is the
one effect that needed the split at first: fixed wheels look like gear left down.
`fixed_gear` has since covered that, and the two stay for their speeds.

Dropped:

- **One default for every aircraft,** once `fixed_gear` left gear buffet the
  only difference between the two and covered it. A helicopter's whole flight
  is at speeds a jet barely flies at, so one set of curves cannot suit both.
- **Reading SimAppPro's stock and Advanced profiles by aircraft name.** It
  ties the converter to SimAppPro being installed, its folders cover only 66
  official modules (113 of the aircraft our profiles cover have none, the
  C-130J among them), and some of its names differ from DCS's (`MIG-21Bis`,
  `OH-58D CPG`).
- **Copying a profile per unsupported aircraft.** Pointing at one file does
  the same with nothing to go stale.
- **Retractable and static gear in place of fixed wing and rotary,** to put the
  Ka-50 right. It would put the Ka-50 on the F-16's curves, and lose the tuning
  for slower aircraft. Nor a tick for static gear beside the choice: two Rotaries
  to pick from is less to explain.
- **Gear buffet only once the gear has been seen moving this flight.**
  Generic and needs no second default, but it gives nothing on the first
  climb-out, and that is when buffet tells a pilot they forgot the gear.
- **Rotary or fixed wing picked from DCS's export**
  (`LoGetSelfData().Type`). Never seen, and the Mi-24P and Ka-50 would need
  exceptions anyway; a choice the user can see and change does both.

### Where SimAppPro keeps its own

For importing, under `%APPDATA%\SimAppPro\ShakeEffect`:

| Folder                                          | Holds                                                                                                         |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `default\DCS\<aircraft>\<grip>{00000000-...}`   | WinWing's stock profile, one per aircraft and grip                                                            |
| `files\<id>`                                    | the user's library: each downloaded or saved profile, named by an id (`1700230966102`), no other name on disk |
| `active\DCS\<aircraft>\<grip>{<instance guid>}` | the profile chosen for that aircraft and grip in Advanced mode, a copy of a library file                      |

`<grip>` is the grip's SimAppPro name (`F15EX_HANDLE_L`); the guid in braces
is the throttle's DirectInput instance guid, so a profile belongs to one
physical throttle. Each grip has a mode in `config.json`,
`DevicesDynamicVibrationMotorConfig`, keyed by part id in decimal
(`"48897": {"mode": "advanced"}` for `0xbf01`): `disabled`, `default`, or
`advanced`; a grip not listed is `default`. Seen 2026-12-09 by downloading a
profile for each F-15EX handle in the F-16 and diffing the folder. The file
format is the same as the stock profiles'.

## The converter's side

Built 2026-12-09 in `crates/dsc-cli/src/haptics.rs`, with the line parser and
the player in `crates/dsc-haptics`. Flown 2026-12-09 in the F-16 on the
F-15EX handles: every effect felt right.

**Bench tested 2026-12-09** on the Orion II, no DCS: made-up lines sent to
16541 for a cannon burst and a touchdown. Both handles answered the 250 ms
heartbeat, both vibrated, and each event started strong and tapered off,
the curve played over its length rather than SimAppPro's flat pulse. The
`stop` line and the converter's exit both left the motors still.

- **Which grips.** A part's motor is in the device data: `"motor": 0` on the
  F-15EX handles in `data/devices/winctrl.json`, the LED index the motor
  takes. When a device with a motor part is opened, the converter broadcasts
  the heartbeat and waits 250 ms; the parts that answer are the grips
  fitted. If none answers, every motor part listed is taken as fitted. A
  replug opens the device again and asks again.
- **Started only with a grip.** Nothing listens on 16541 until a grip with a
  motor is plugged in, as every input reader waits for its device. A port
  already taken or a profile that cannot be read is one warning in the
  session log, and haptics stays off for that run.
- **Its own thread, through the panel's writer.** The main loop waits up to
  a frame (40 ms) for DCS-BIOS, twice the motor's beat, so haptics reads its
  lines on a thread of its own. It posts the motor's value into the
  throttle's own writer, the same mailbox as its lamps, so the two never
  cross on the wire and the throttle is opened once.
- **One step per line.** Each line is played as it arrives: the script
  already sends one per 20 ms of sim time, and a triggered curve moves with
  sim time, so it stops where it is in a pause. The value goes out only when
  it changes. The throttle's grips and the stick's are played apart, each by
  its own profile, and a change to one leaves the other playing. Which a grip
  is comes from `"grip"` beside its `"motor"` in the device data. A profile is
  read only while a grip of its kind is plugged in.
- **Stopping.** The motors go to 0 at the script's `stop` line, after 250 ms
  without a line (lines arrive every 22 ms; a pause or a menu stops them),
  and at exit, before the writers finish so the zero is not lost. A silence
  forgets the flight, so the first line after it fires nothing.
- **No trigger on the first line.** With nothing to compare against, an
  aircraft that spawns on its wheels has not touched down. Sim time going
  backwards is a new mission, and starts afresh the same way.
- **A changed profile is played while flying.** The file is looked at every
  half second, and one that has changed is read and played from the next line,
  so a save in the editor is felt at once. One that will not load, or is gone,
  leaves the curves already playing, said once in the haptics log, and is
  played when it is mended. Only where nothing was playing yet, at an
  aircraft's start, does a custom file that will not load play as fixed wing,
  and it too takes over once it loads.

## Editing

**Edit**, beside **Grip vibration**, opens the chosen profile with a card for
each effect (#220). `crates/dsc-haptics/src/document.rs` makes the changes.

- **Max Strength** is the strongest the effect gets, 0 to 100. It is kept as
  `dscStrength`, what the whole curve is multiplied by, apart from the points,
  so turning an effect up and back down loses nothing. SimAppPro ignores it.
- **Starts at** and **Full strength at**, in knots, for an effect that gets
  stronger with speed, whether speed is its curve's `x` or picks between its
  rows. The curve between is stretched or shifted to fit and keeps its shape,
  and the range the input is held to moves with it.
- **Advanced** shows the curve itself, as a graph of the strength it plays
  (`shape.rs`), in knots, seconds and percent rather than DCS's units. Points
  are dragged, added (before or after the one selected, or by a click on the line), deleted, or typed
  exactly.
  - **One line per row.** An effect with a condition has a curve for each speed
    in its file, and the graph edits one while the others show faint. The format
    gives them one shared `x`, so moving a point sideways, adding or deleting it
    is done to all of them. Try plays the one chosen while the graph is open,
    and the strongest while it is closed.
  - **A smoothed curve turns straight at its first change.** A lone row plays as
    a fitted polynomial that misses its own points, so a point dragged to 60
    would not play 60. Its points start from what it played there, and the row
    is written twice, which plays straight lines in SimAppPro too. Turning one
    off, on or up leaves it smooth.
  - **What is drawn is what plays,** so the strength is in the points,
    `dscStrength` goes, and strength or speeds set after apply on top.
  - **An effect that fires ends at its last point** once that point is moved,
    which is how it is made longer or shorter.
  - **The editor has no curve code.** It asks the converter's own after each
    change, so the graph cannot disagree with the motor.
- **Everything else in the file is kept:** keys nobody here knows, `dscTexture`,
  the order, and numbers written as text.
- **Name**, in the window's bar, is the profile's own, and **Save** renames one
  saved here along with its other changes. Read only for a shipped one.
- **Save as new** asks for a name before it writes, with a free one filled in, and
  says in the same place if the name is taken.
- **Which aircraft get it, and on which grips,** is asked once it is saved: only
  the one open, or all that ship with the shipped profile it was made from. The
  two Rotaries are apart here: one without gear buffet never reaches the Ka-50
  or Mi-24P, which would lose it by accident.
  - **Throttle and stick are both ticked** to start with, since most profiles are
    for the aircraft rather than one grip. The one open takes it on the grips
    ticked, even one that was off. Closed without an answer, it goes on the grip
    it was opened from.
  - **What an aircraft counts as** is how it ships, or for one the user made, what
    it plays now.
  - **Left alone:** any other aircraft that is off, and a grip not ticked. One playing a
    profile somebody chose is changed, and the question names it first.
  - **The others are written at once,** the choice and nothing else. The one
    open is not: it may hold other changes nobody has saved.
- **Only profiles of the aircraft's kind are offered**, in **Grip vibration** and
  when one is deleted: fixed wing and rotary are tuned apart. What it plays now
  always shows, both Rotaries are one kind, though the one with gear buffet is not
  offered for fixed gear, one made from a file of the user's own is for either, and an aircraft the
  user made is offered both, since nothing else says what it is.
- **Delete profile**, for a saved one only, names the aircraft that play it on
  either grip and asks what they play instead, the shipped one it was made from
  unless another made for the same aircraft is picked. They are all moved first and the file goes last, so
  if one cannot be written nothing is deleted.
- **A saved profile** is `user-haptics\<id>.json` in the data folder, in the
  shipped ones' format with `dscVersion`, `dscName` and `dscBase`, the shipped
  profile it was made from, which **Reset** goes back to. An aircraft profile
  names it by its id, which never changes, so a rename touches no aircraft.
- **Never written over:** a shipped profile, but for a development checkout
  (`env=dev`), where that is how they are tuned; a file outside the data
  folder, SimAppPro's included; and one saved by a newer converter.
- **Import Haptics**, on the profile list, copies in a profile made or
  downloaded in SimAppPro, and only reads the file. It is there while a throttle
  or stick with a motor is plugged in. Moved from beside **Edit** 2026-12-26: it
  adds to the profiles every aircraft picks from, not to one aircraft.
  - **The user says what it is for,** fixed wing or either rotary, because the
    file does not; none is filled in, since a wrong one would go unnoticed. That
    one is its base, so it is reset to and offered like any other.
  - **Then whether every aircraft of that kind plays it,** or none yet, and on
    which grips.
  - **Effects it lacks are added from the base:** ours as the base has them,
    since SimAppPro knows none, and any of SimAppPro's it is missing or has no
    curve for (`"points": {}`, seen in a downloaded one's touchdown), turned
    off. Nothing plays that did not, and every effect has a card. Any already in
    the file are kept.
  - **The name is asked,** and written in the copy as `dscName`. One in the file
    is suggested first, then the file's own. SimAppPro writes neither: its
    library's files are numbers with no extension and no name inside, nor
    anywhere else on disk (looked for 2026-12-26), so the picker has no filter.
  - **Checked before anything is asked** (`Document::check`), the one file picked
    and no other: under 1 MB, JSON, at least one of SimAppPro's effects with a
    curve, and every curve one that plays. Playing a file skips what it cannot
    use, but a copy would keep the fault. An effect nobody here knows, from a
    newer SimAppPro, is kept. All 1820 stock profiles of SimAppPro 1.17.19 pass.
  - **A file in another shape** is refused with the reason and its path, and the
    user is asked to send it in #help on Discord: most likely SimAppPro has
    changed its format.
  - **The picker opens in SimAppPro's library,** `ShakeEffect\files`.
  - **A failed download is refused as one.** SimAppPro keeps the server's answer,
    `{"errno":1000,"errmsg":...}`, under the profile's number.
- **Export...**, for a saved one only, writes a copy as it was last saved.
  **Import Haptics** fills in its name and what it is for, since the file says
  both. Asked for 2026-12-26.
- **Reset** on a card puts one effect back to the shipped profile it was made
  from, and **Reset all** every one of them. Neither is written until **Save**.
- **The two Rotaries are kept the same** but for gear buffet. In a development
  checkout, saving one offers to make the other match. Fixed wing is left out:
  its speeds are far from a helicopter's.
- **Not said: how many aircraft a save changes.** Planned in #220 and dropped
  2026-12-26. The dropdown shows what each plays, and Delete lists them.
- **Fixed gear** has no gear buffet card, as the converter plays none.

## Sharing

Exporting an aircraft puts the haptic profiles it plays in the file with it
(`editor/src-tauri/src/haptic_share.rs`), under `haptics`, by the id the aircraft
names each with.

- **Never a default.** Everyone has the shipped ones, so the aircraft only names
  them. What it has chosen decides, not what is in the file: a saved copy of one
  goes even if nothing in it was changed.
- **A Custom file goes as a saved profile,** since its path means nothing on
  another machine. One that is gone plays fixed wing here, and goes as that.
- **An import writes over nothing.** Each comes in under a name shown in the
  dialog, its own to start with. If that is taken the dialog says so, and
  waits for another. **Import Haptics** does the same.
  - Dropped 2026-12-26: comparing the curves, to use one already here that plays
    the same, and to send an unchanged copy of a default as the default. Too much
    can go wrong in comparing nested files, and a name is a check the user can
    see. Importing the same aircraft twice therefore adds a second copy, under a
    second name.
- **One named but not in the file plays fixed wing.** Its id may be a different
  profile here, and `my-fixed-wing` often would be.
- **Merging leaves haptics alone,** as it does everything but lights and pages.

## Try

Each card in the editor's **Edit** window has a **Try** button that plays the
effect on the throttle's or the stick's grips without flying, with changes not
saved yet, and whether or not the profile turns it on (#220).

The converter owns the grips, so the editor asks it, on the flight data's port,
one line of text per datagram (`crates/dsc-haptics/src/trial.rs`):

```
dsc-try 1 throttle 140      the motor's strength, 0 to 255, every 20 ms
dsc-try 1 throttle stop     back to whatever the flight plays
dsc-try 1 ok                the answer, or no-grip
```

- **Strengths, not an effect's name.** The editor works the curve out, so one
  not saved yet can be tried, and the converter needs to know nothing about it.
- **The motor always stops.** At the editor's stop, after 250 ms without an
  ask (an editor closed or crashed), after 10 seconds whatever is asked, and at
  the converter's exit. Only a killed converter can leave one running, as in
  flight.
- **It plays in place of the flight,** on that kind of grip only, and the
  flight carries on after.
- **What is played** (`Preview` in `player.rs`): a triggered effect as it
  fires, the cannon as a one second burst, since one round is over too soon to
  judge. A continuous effect runs its input from one end of its range to the
  other in 4 seconds, in the row that holds its strongest point.

Dropped: a control message on the instance lock's port, 16539. The main loop
reads it, which waits up to 40 ms at a time, and a motor needs the haptics
thread's beat.

## Logs

Haptics keeps its own logs, out of `dcs-signal.log`, by that log's rules:
this session's file and the one before it as `.bak`, and a cap past which
the session rolls over into the same pair, so nothing grows without end.

| File                                              | Written by                                                                                                                                                                                                                                            | Cap   |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| `Saved Games\DCS\Logs\dsc-haptics.log`            | the script: start, stop, each distinct error once; in debug mode, every field's changes too                                                                                                                                                           | 10 MB |
| `dcs-signal-haptics.log`, beside `dcs-signal.log` | the converter: grips found and the throttle they are on, the profile and the effects it plays, lines starting and stopping, effects firing and the motor's value with the effect giving it (one line a second each, as the main log throttles gauges) | 10 MB |

**Debug mode** is an empty file named `debug` in the script's folder,
`Scripts\DSC-Haptics`, looked for at each mission start. It logs every
field's changes the way the main log does its signals: a field's first value
when it arrives, then at most one line a second with the latest value and how
many changes it stands for. Off by default, because the converter's own log
already says what arrived; it is for checking the script without the
converter.

A session is one mission for the script, which DCS loads afresh with
`Export.lua` each time, and one run for the converter, opened when haptics
starts, so a user with no grip never gets the file. The main log says only
whether haptics is on and where its log is. The converter's file is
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
