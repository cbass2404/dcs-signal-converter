# DCS-BIOS-shaped sources

Some cockpit data that DCS Signal Converter needs, DCS-BIOS does not export
yet. A source fills one such gap with an optional script that runs inside DCS
beside DCS-BIOS and speaks DCS-BIOS's own language: the same wire format, the
same kind of signal list, the same naming. The converter treats what it sends
as if DCS-BIOS had sent it. The engine, the config crate and the editor know
nothing about any particular source.

The one source so far is the C-130J's CNI-MU screens (#194), in
`tools/sources/C-130J-CNI`.

## The convention

| What | Where |
|---|---|
| Script and its files | `Saved Games\DCS\Scripts\DSC-Sources\<Source>\` |
| Signal list | `...\DSC-Sources\<Source>\doc\json\<Module>.json` |
| Export.lua | one line per source, its own `pcall(dofile(...))` |
| Wire | DCS-BIOS frames, UDP to `127.0.0.1:16540` |
| Addresses | `0xF000` up to, not including, `0xFFFE` |

**The signal list** is a DCS-BIOS module file: categories, controls,
`outputs` with `address`, `max_length` and so on. The catalogue builder folds
every `DSC-Sources\*\doc\json\<Module>.json` into the DCS-BIOS module of the
same name. Where both have an identifier, DCS-BIOS's entry is kept: the day
DCS-BIOS exports the same thing, it takes over with nothing to change in a
profile. The files are part of the catalogue's stamp, so installing or
removing a source rebuilds it.

`DSC-Sources` is found from the DCS-BIOS folder the catalogue is built from
(`Scripts\DCS-BIOS\doc\json`, three levels up), so a DCS-BIOS somewhere
unusual brings its sources with it. A list whose module DCS-BIOS does not
have is left out, as is one that does not parse: a source is optional, and
DCS-BIOS's own signals must still load. `index.json` lists, under `sources`,
each source that added at least one signal. With no source installed the
stamp is the same as before sources existed, so nobody rebuilt for them.

**The wire** is DCS-BIOS's: `55 55 55 55`, then writes of address, byte
count and data, all little endian. Each datagram is a whole frame starting
with the sync. The converter decodes it with the same decoder it uses for
DCS-BIOS and applies it to the same state.

**The listener** is the daemon's DCS-BIOS listener with a second socket,
`127.0.0.1:16540`, read without waiting after each DCS-BIOS datagram or read
timeout. DCS-BIOS sends 30 frames a second in a mission, so a source's line
lands within a frame. Each source datagram gets a fresh decoder, so a line
ending in `U` cannot run into the next datagram's sync. The socket is bound
without `SO_REUSEADDR`: a unicast datagram reaches only one of the sockets
sharing a port, so a second reader would quietly take lines from the first.
The second is refused instead, and the daemon logs it and runs without
sources. `dcs-signal listen` and `learn` read the port when it is free and
say so when it is not; the editor's learn mode does not read it, because it
runs beside the daemon, which must keep every line.

**Removing a source** is deleting its Export.lua line and its folder. Nothing
else refers to it.

## Why it is shaped this way

- **A script, not engine code.** Aircraft knowledge stays out of the engine
  (profiles hold layouts, the engine stays generic). The data has to be read
  inside DCS anyway, so the aircraft-specific work happens there.
- **Shaped like DCS-BIOS.** DCS-BIOS is where this data belongs and where it
  will most likely end up. Matching its wire, its catalogue and its naming
  means a source can be retired by deleting it, and the profiles built on it
  keep working.
- **Its own Export.lua line,** rather than a hook inside another script
  (the haptics script, [HAPTICS.md](HAPTICS.md)), so each can be installed, skipped or removed alone.
- **The installer shows the line; the user adds it.** Setup copies a source's
  folder when it is ticked and removes it when unticked or uninstalled, but
  never opens `Export.lua`. Other tools (DCS-BIOS, SRS, VAICOM and more)
  write that file too, and an edit that goes wrong there stops all of them
  and lands on us as a support question. A read-only box with a Copy button
  is the whole step. A line left behind after the folder goes does nothing,
  because it runs inside `pcall`.
- **Unicast to loopback on 16540,** not DCS-BIOS's multicast group. Other
  DCS-BIOS clients on the network (Arduino hubs, other apps) never see
  addresses they do not know. 16539 is the converter's instance lock, so the
  next port up.
- **Addresses from `0xF000`.** DCS-BIOS gives each module a hand-assigned
  base; the highest in use ends below `0xB300` (the C-130J's, `0xB2F4`), and
  its metadata sits at `0xFFFE`. `0xF000` leaves room for DCS-BIOS to grow
  and 4094 bytes for sources.
- **No `0xFFFE` end-of-update word.** That word is DCS-BIOS's update counter,
  and the converter reads it from the real stream. A source sending its own
  would clash with it, and the converter does not need it to apply writes.

Dropped:

- **The WCtrlDcsBiosBridge packet** (JSON with the page's raw blocks, laid
  out by C# in the app). Laying the page out in the converter would put
  C-130J code in the engine.
- **Multicast** to DCS-BIOS's group, for the reason above.
- **A thread per socket** feeding one queue. Draining the sources after each
  DCS-BIOS receive gives the same latency with no thread and no lock.
- **The installer adding the line to `Export.lua`,** or offering to. See
  above.
- **Failing the catalogue on a broken source.** A source is optional;
  losing every DCS-BIOS signal to one bad file is the worse outcome.
- **Fixed indicator ids.** The C-130J's are 8, 9 and 10 today, but the list
  is the module's to reorder. The script finds them instead.

## C-130J CNI-MU

`dsc-cni.lua` reads the three CNI-MUs' indications, lays each page out on the
unit's 25x14 grid with `render.lua`, and sends every line with a format line
beside it.

| Signals | Address |
|---|---|
| `PLT_CNI_LINE1`..`14`, each with `_FORMAT` | `0xF000` |
| `CPLT_CNI_LINE1`..`14`, each with `_FORMAT` | `0xF2D8` |
| `AUG_CNI_LINE1`..`14`, each with `_FORMAT` | `0xF5B0` |

Each string is 25 characters and starts on a word, so a line takes 26 bytes,
followed by its format: 2184 bytes for all three units. The categories are
the ones DCS-BIOS gives each unit's keys and lamps ("PLT
Communication/Navigation/Identification Management Unit" and so on), so the
lines sit beside the unit's `FAIL_LED` in the editor.

**Format** is DCS-BIOS's alphabet from the F-16 DED: `i` inverse, `b` big,
space otherwise. A selected field on the CNI is both big and inverse and takes
`i`; on the converter it draws inverse at the size the page gives it. Most of
a CNI page is small, so profiles set `small` and let `b` undo it.

**Characters** go out as the module wrote them: `^` for a degree sign and `]`
for an empty field's box. The C-130J profile's `replace` draws them as glyphs,
as profiles do for DCS-BIOS's own stand-ins.

**Layout** is a Lua port of WCtrlDcsBiosBridge's C# (MIT, commit `c81bf96`):
the page schema (`pages.lua`, generated from the bridge's
`c130j-cni-pages.json` by `tools/c130j_cni_schema.py`), the page resolver, the
block matcher, the highlight variants, the radio power, the INAV corner and
the session map. The indication carries values and element names but no
position, size or highlight, so all of that comes from the schema and from
which element of a pair the sim drew. `regex.lua` matches the subset of .NET
regex the schema uses, checked against Python's `re` on 306,340 cases.

**Finding the units.** The three are registered one after another, pilot
first. The lowest indicator showing a page titled `cni_title` is taken as the
pilot's. Each unit is trusted only once its own indicator has shown such a
page, so a neighbouring indicator is never drawn on a CNI. If the pilot's was
dark when the copilot's was found, the two indicators below are looked at
again every 5 s and everything moves down when one lights.

**Cost.** The script runs on the sim's thread. Laying out a page costs about
2 ms on average and up to 6 ms once its values have been seen; a page seen for
the first time costs up to about 40 ms (DCS's `luae.exe`, the bridge's
captures). So one unit is laid out per tick, at most 10 ticks a second, and
only when its page, a radio's power or the ship solution changed. Everything
is sent again every 2 s, so a converter started mid-mission has every line
within that.

**Tests.** `python tools/c130j_cni_test.py` runs, under DCS's own `luae.exe`:

1. `render.lua` over the bridge's 35 captured pages, against what the bridge's
   own C# made of them (`tools/c130j-cni-test/expected`), cell by cell;
2. `scenarios.lua`, the bridge's multi-page tests (radio power, INAV corner,
   session map) ported with the same inputs and expectations;
3. `export.lua`, `dsc-cni.lua` itself against a stand-in sim, its datagrams
   decoded as the converter decodes them;
4. the signal list against the addresses the decode found them at.

**A module update** that changes the CNI's pages means a new schema: run the
bridge's `tools/cni-schema/extract.lua` and its validation, then
`tools/c130j_cni_schema.py` on the result, and the tests above.
