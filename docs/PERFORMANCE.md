# Performance and install size

The daemon was measured 2026-12-26, on the 1.0.0-beta.021 release build, on an
i9-12900KF with 64 GB, Windows 11, release builds from rustc 1.98.1, with
nothing else open: no browser, no chat. Every figure is from the panels
driven for real; the benchmark has no dry run, since writing to the panels
costs more than deciding what to send and a dry run cannot see it. The editor
figures are from 2026-09-18 and the install sizes from the 1.0.0-beta.021
preview build of 2026-12-15.

## Summary

- The daemon uses about 70 MB of private memory and about 1.3% of one core
  in flight, 0.4% deciding what to send and the rest mostly writing to the
  panels and reading their keys. Waiting for DCS it uses about 0.2%.
  Under a stream far heavier than DCS produces, every lamp and screen
  changing every frame, it uses 4.5%. On an i5-12400F, the most common
  gaming CPU, expect about 1.2 times these figures (estimated, see
  [Other CPUs](#other-cpus)).
- The editor uses about 165 MB, almost all of it WebView2. It uses no CPU while
  idle.
- The installer is 5.4 MB. Installed, the program comes to 27 MB, and the
  catalogue it builds on first run adds about 10 MB.

## The daemon

`dcs-signal run` with the A-10C II profile, against a synthetic DCS-BIOS
stream, with every panel connected and driven but the Total Controls MPDs
(see the beta.017 row of [Release runs](#release-runs)). Each scenario was measured
for 60 seconds, after 3 seconds of warmup that absorb the startup and
module-load flood, in one pass. Peaks are the busiest 1-second sample.

**The A-10C II is the baseline** because it is among the modules most
often flown, and middling in how much its profile reads: lamps on every
panel and one MCDU page that passes the CDU's own text through. It stands
for the average user, and every release is measured with it.

| Scenario | Frames/s | CPU avg | CPU peak | Working set | Private |
|---|---|---|---|---|---|
| idle | 0 | 0.23% | 0.30% | 83.3 MB | 70.2 MB |
| typical | 30 | 1.26% | 3.36% | 84.2 MB | 71.0 MB |
| stress | 60 | 4.48% | 5.16% | 84.1 MB | 70.6 MB |

Where the CPU goes, by thread, same pass:

| Scenario | Main loop | Panel writers | Page key readers | Windows' threads |
|---|---|---|---|---|
| idle | 0.14% | 0% | 0% | 0.09% |
| typical | 0.37% | 0.53% | 0.27% | 0.09% |
| stress | 1.19% | 2.60% | 0.61% | 0.09% |

Typical moves more between passes than the others: on beta.016 two passes
the same day read 1.02% and 1.25%, and that same build read 1.67% on another
day. A difference of a few tenths between releases is not a change unless
both were run back to back.

### The most data-intensive profile

The Mosquito FB Mk VI reads the most: four MCDU pages and a UFC and DED
page, all built from its readings, so nearly every gauge it has is on a
screen. Measured once, 2026-10-26, on beta.016 back to back with the
A-10C II, to show that more pages and more readings do not cost
noticeably more. Not repeated each release, so both columns are beta.016's.

| Scenario | A-10C II | Mosquito | Mosquito main loop | Mosquito private |
|---|---|---|---|---|
| idle | 0.14% | 0.14% | 0.14% | 61.9 MB |
| typical | 1.0 to 1.25% | 1.43% | 0.53% | 62.4 MB |
| stress | 4.11% | 3.03% | 0.91% | 62.0 MB |

- **Only the page on the screen is worked out.** The engine resolves the
  fields showing on a driven screen and nothing else, so the three MCDU
  pages not showing cost nothing. The main loop is about 0.1% above the
  A-10C II's at typical.
- **What it adds at typical is MCDU writes.** Its page is drawn from
  readings, and the random stream moves one nearly every frame, so the
  MCDU was sent 377 reports a second against 192. In flight its gauges
  move far less: two minutes in the Mosquito on beta.004 sent 185 to 207.
- **Stress is lower** because fewer of the signals it binds to lamps
  change: the ICP was sent 112 reports a second against 245, and the
  PTO2 116 against 149.

These are with Ctrl as the page modifier. A controller button costs more;
see [A controller button as the page modifier](#a-controller-button-as-the-page-modifier).

- **idle:** no stream at all, which is the daemon waiting for DCS. With no
  aircraft loaded it reads no page keys and writes nothing.
- **typical:** 30 frames a second. Each frame moves 20 integer outputs and
  one text field, and the whole map is re-exported every 300 ms. That is
  heavier than DCS-BIOS, which resends two words a frame (see
  `crates/dsc-bios`).
- **stress:** 60 frames a second, and every output in the module takes a new
  random value in every frame. Every bound lamp and every display field
  changes every frame, which no real cockpit does.

CPU is a percentage of one core, from exact cycle counts. Other programs
open make less difference than they did, since cycles are counted per
thread, but measure on a quiet machine anyway, so that one run compares
with the next.

**Why cycles and not process times.** Figures before 2026-09-30 came from
`GetProcessTimes`, which does not time threads: at each 15.6 ms clock tick
Windows charges the whole tick to whichever thread is running. Each page key
reader wakes 100 times a second, for every input report its panel sends,
changed or not, and runs for microseconds. When those wakes happened to line
up with the tick, a reader was charged whole ticks for them, and when they
did not, it was charged nothing. That is why idle once read anywhere from
0.05 to 0.52% and peaked at 4.68% with no stream at all. The same noise hid
what writing to the panels costs, which is why the benchmark dropped live
runs on 2026-09-22 and took them back once cycles were counted. The tool now
reads `QueryProcessCycleTime` and `QueryThreadCycleTime`, which count every
cycle a thread runs.

**The page key readers run only in flight.** The UFC, ICP and MCDU each send
100 identical input reports a second with nothing pressed, and a reader wakes
for every one. Until beta.011 they did so whether DCS was running or not, and
were about 70% of idle. Now a reader runs only while the profile in use
drives its panel, so with no aircraft loaded none runs, and idle fell from
0.50% to 0.15%.

- **Repeats are passed over.** A reader used to ask Windows which buttons
  every report held. Now it compares the report with the last one and asks
  only when they differ, which cannot lose a press: the same bytes hold the
  same keys. Measured before and after, the readers came down by about
  0.1% of a core together.
- **Only a panel with a page to swap to is read.** Since beta.012 a reader
  runs only when its panel's screen has a second page, since page keys
  have nothing to do otherwise. The A-10C II's UFC has none, so its reader,
  0.11% at typical on beta.011, no longer runs, and the readers came down
  from 0.59% to between 0.26 and 0.36% at typical.
- **What is left is waking up.** In flight, about 0.1% of a core for each
  panel that is read. Windows buffers reports, so a reader could wake 30
  times a second and take
  several at once, for up to 33 ms more before a page key acts. Not done: it
  would save perhaps another 0.2%.
- **They climb while their panel is written to**, since its input reports
  then change and a repeat can no longer be passed over: the MCDU's to
  0.11 to 0.22% at typical and 0.39% under stress, the ICP's to 0.51%
  under stress.
- **The Kneeboard CDU is not in these figures.** The benchmark's profile
  leaves it off, so neither its key reader nor its web page runs. Its page
  keys are the keyboard's digits, which Windows hands over only when a key
  is pressed, so the reader should cost next to nothing. Not measured.

**Lamps and screens are sent at most once a frame**, 40 ms, 25 times a
second. The first change after a quiet spell goes out at once, and the rest
of that frame goes out together, from the latest state. Before, a lamp was
resolved and written on every datagram that moved it, so under stress a
flickering lamp was rewritten 60 times a second.

### How the builds compare

One pass each, quiet, panels driven: 51b5f6b, in which the MCDU paused the
whole converter for 40 ms after every screen; 922ddac, which paced the MCDU
without pausing but still wrote every panel from the main loop; beta.004,
which writes each panel from its own thread; and beta.005, which changed
profiles and nothing that runs per frame.

| Live | 51b5f6b | 922ddac | beta.004 | beta.005 |
|---|---|---|---|---|
| idle | 0.51% | 0.49% | 0.47% | 0.47% |
| typical | 1.29% | 1.25% | 1.35% | 1.31% |
| stress | 2.53% | 3.81% | 3.85% | 3.43% |
| typical, main loop | 0.77% | 0.74% | 0.30% | 0.33% |
| stress, main loop | 1.74% | 2.85% | 1.00% | 1.05% |
| typical, datagrams read of about 1,893 sent | 1,889 | 1,889 | 1,890 | 1,890 |
| stress, datagrams read of about 3,785 sent | 843 | 3,779 | 3,779 | 3,778 |
| longest main loop pass, typical | not recorded | 771 ms | 13 ms | 0 ms |

- **51b5f6b fell behind under stress.** It read 843 of 3,785 datagrams.
  Each MCDU screen held the whole converter for 40 ms, the stream queued up
  behind it and most of it was dropped, and on the panel the screen
  changed, froze and jumped. The same stall is what made a constantly
  changing MCDU page, the Mosquito's, lag and then catch up in flight.
  Every later build reads everything; their CPU under stress is higher
  because they do the work 51b5f6b threw away.
- **Writing moved off the main loop.** Every report to a panel blocks for
  about 1 ms, USB's polling interval, and 922ddac spent that time in the
  main loop, two thirds of every second under stress. Now each panel's
  writes happen on its own thread, `write <device>`, and the main loop only
  reads, decodes and decides what to send. Total CPU is about the same;
  handing each batch to the writers costs about 0.1% at typical.
- **The pause at aircraft load is gone.** The MCDU's font, about 600
  reports, used to hold the main loop for about 0.8 s when an aircraft
  loaded. It now goes out on the MCDU's own thread. The longest pass seen
  since, 94 ms once under stress on beta.004, is probably the sweep at
  aircraft load, when every lamp and screen is worked out at once while the
  stream is still pouring in; not confirmed.
- **Stress costs more than typical because every send carries
  everything.** The frame holds sends to 25 a second however fast the
  stream runs, but under stress every lamp and screen changes every frame,
  so each send carries all of them: 149 reports a second to the PTO2
  against 7 at typical. No cockpit changes everything at once.
- **Stress rose from 3.6% to 4.4% in beta.009 because the backlights now
  follow a knob.** The A-10C II backlight row used to be held on; it now
  follows the left console knob, and stress moves that knob every frame,
  so every backlight on every panel is sent at the frame cap: the UFC went
  from 0.4 reports a second to 37 and the PTO2 from 95 to 149. The main
  loop and the key readers are unchanged. In flight the knob sits still.

What each panel was sent, per second, on beta.021. Busy is the share of
each second its writer spent blocked on USB, which holds up nothing else:

| Panel | Typical | Busy | Stress | Busy |
|---|---|---|---|---|
| MCDU Captain | 99 reports | 10% | 281 reports | 28% |
| ViperAce ICP | 17 reports | 1.7% | 239 reports | 24% |
| PTO2 | 6.6 reports | 0.7% | 146 reports | 15% |
| Orion Rudder Pedals | 2.5 reports | 0.3% | 54 reports | 6% |
| CarrierAce UFC | 2.1 reports | 0.2% | 37 reports | 4% |
| VIRPIL Rotor TCS Plus | 0.6 reports | 0.1% | 12 reports | 2% |
| HSS sketch board | 1.8 reports | 0% | 19 reports | 0.2% |
| Orion Throttle | 1.4 reports | 0.2% | 34 reports | 4% |

- **The MCDU costs most because a text screen is always sent whole**, 16
  reports for plain characters.
- **It was sent about twice that until beta.021.** Every paint declared the
  screen's layout again before the text (#204). Now the layout goes only when
  it changes: on beta.016 the MCDU took 192 reports a second at typical and
  428 under stress.
- **A panel that falls behind skips to the latest.** Its mailbox keeps only
  the newest of each lamp and screen, and about 4 MCDU screens a second
  under stress were replaced by a newer one before they went. The MCDU is
  ready again 40 ms after its last screen finished; a paint that comes
  sooner waits in the mailbox, and the panel's lamps do not wait for it.

**Real flight matches typical.** Two minutes in the Mosquito on beta.004,
from the log's status lines: the MCDU took 185 to 207 reports a second,
against typical's 185 then, with its writer busy 18 to 21% of
each second. The longest main loop pass was 2 ms, aircraft load included,
so the 94 ms pass under stress belongs to that scenario and not to flying.

**Memory is up about 8 MB since beta.016**, 61.9 MB private at idle then
and 70.2 MB on beta.021. Most of it came in beta.019, with the airliner
devices and their rows in every profile (see its row below).

**Memory went up about 7 MB from beta.011 to beta.016**, 54.9 MB private at idle
then and 61.9 MB, over five releases that added profiles and
the DSC board support. Not profiled.

**Memory went up about 16 MB from beta.005 to beta.008, most of it in
beta.006.** Idle passes of each release, back to back on 2026-10-04, read
29.1 MB private for beta.005, 40.0 MB for beta.006, 42.2 MB for beta.007
and 44.8 MB for beta.008. beta.006 added switch pieces, stored signals and
flashing lamps. The shipped data grew 0.3 MB over the same releases and the
catalogue not at all (51 files, 11 MB). Not profiled.

**Memory is up about 11 MB since 2026-09-22.** The catalogue has not grown
(still 51 files, 11 MB), so it is the profiles, pages and screens added
since then, and about 1 MB for the open panels. Not profiled.

**What the numbers show.** CPU follows how much actually changes, not how many
frames arrive. That matches the engine's design: `BiosState::apply` reports
whether a word moved, and only words that moved are resolved against the
profile. Memory rises about 3 MB under stress, holds there, and did not grow
during any run.

**Where the memory goes.** This has not been profiled. The daemon loads every
module in `data/catalogue` at startup (51 files, 11 MB of JSON), and that is
the likeliest owner of most of it. Loading only the active aircraft's module
was considered and turned down: learn mode and the startup profile checks need
every module, and they are worth far more than a few megabytes.

## Release runs

Every release that changes code is benchmarked before it ships, and gets
a row here whether or not anything changed, so a later change can be
dated to the releases between which it appeared. A release that changes
only profiles is not run, and its row says so. Live, quiet machine, A-10C II profile, one 60 s
pass per scenario. Memory is private memory at idle; the 2026-10-04 column
was measured for every release back to back, so those compare with each
other.

| Release | Run | Idle | Typical | Stress | Memory at the run | Memory, 2026-10-04 | Result |
|---|---|---|---|---|---|---|---|
| beta.004 | 2026-09-30 | 0.47% | 1.35% | 3.85% | not kept | not measured | First run with panel writer threads |
| beta.005 | 2026-09-30 | 0.47% | 1.31% | 3.43% | 34.3 MB | 29.1 MB | Baseline for the tables until beta.008 |
| beta.006 | before release | not kept | not kept | not kept | not kept | 40.0 MB | No notable change in CPU |
| beta.007 | before release | not kept | not kept | not kept | not kept | 42.2 MB | No notable change in CPU |
| beta.008 | 2026-10-04 | 0.47% | 1.28% | 3.62% | 44.6 MB | 44.8 MB | No notable change; memory up about 11 MB since beta.005, mostly beta.006, still small |
| beta.009 | 2026-10-05 | 0.45% | 1.41% | 4.38% | 47.5 MB | not measured | Ctrl as modifier. Stress up 0.8%: the backlights follow a knob that stress moves every frame. A controller button as modifier adds about 2.5% throughout |
| beta.010 | 2026-10-07 | 0.50% | 1.50% | 4.52% | 50.8 MB | not measured | No notable change. Memory up 3.3 MB, but not from the eight new profiles' size: on a dry run one profile commits 48.6 MB, beta.009's 19 commit 46.0 MB and these 27 commit 49.0 MB, so it moves with startup heap layout, not with data |
| beta.011 | 2026-10-08 | 0.15% | 1.57% | 4.44% | 54.9 MB | not measured | Idle down 0.35%: page key readers run only while their panel is driven, so none runs with no aircraft loaded. Typical and stress unchanged. Memory up 4.1 MB with the Kneeboard CDU and 22 placeholder profiles; not profiled |
| beta.012 | not run | not run | not run | not run | not run | not measured | Profiles, plus DSC board support, which drives no panel here; the reader gating below was first measured in beta.016 |
| beta.013 | not run | not run | not run | not run | not run | not measured | Profiles only |
| beta.014 | not run | not run | not run | not run | not run | not measured | Profiles only |
| beta.015 | not run | not run | not run | not run | not run | not measured | Profiles only |
| beta.016 | 2026-10-26 | 0.14% | 1.02% | 4.11% | 61.9 MB | not measured | Typical down about 0.4%: since beta.012 a page key reader runs only when its panel has a second page, so the A-10C II's UFC reader no longer runs. A second typical pass read 1.25%. Stress down 0.3%, within a pass's spread. Memory up 7 MB since beta.011; not profiled |
| beta.017 | 2026-11-06 | 0.14% | 1.53% | 4.84% | 62.2 MB | not measured | No notable change. Typical and stress read higher than beta.016's run, but beta.016's own build, run back to back the same day, read 1.67% and 5.01%, and a second beta.017 pass 1.61% and 5.06%: the machine, not the code. The Total Controls MPDs are skipped (`--skip-protocol tc`), since they store every level they are sent |
| beta.018 | not run | not run | not run | not run | not run | not measured | Skipped: the panels were packed for a move, and only the HSS sketch board, which arrived that day, was to hand. beta.019 is compared with beta.017; a spike there would rerun beta.017 for a fresh baseline, then beta.018 to place it |
| beta.019 | 2026-12-08 | 0.13% | 1.77% | 5.87% | 68.4 MB | not measured | No notable change. beta.017 rebuilt and run back to back the same day read 0.11%, 1.78% and 5.35%, with 62.5 MB, its own row's memory to 0.3 MB. Stress up about 0.5%, in the panel writers (3.49% against 3.12%): this run also drives the VIRPIL grip and the HSS sketch board, which beta.017 does not know. Memory up 6 MB, 5.6 MB of it before any device is opened: a dry run of each build read 60.7 and 66.3 MB, so it is the airliner devices, their rows in every profile and the new code, not driving the two new devices. The longest pass was 165 ms in stress, and beta.017's same-day run 157 and 158 ms, so it predates this release (#190) |
| beta.020 | 2026-12-09 | 0.23% | 1.97% | 5.91% | 71.3 MB | not measured | No notable change in flight. Idle up 0.1%: the haptics thread, which runs whenever a throttle grip with a motor is fitted, even with no flight data or Grip vibration off, and wakes every 20 ms to check for data (0.07% at idle). beta.019 rebuilt and run back to back the same day read 0.14%, 1.92% and 5.48%, with 68.0 MB; its stress is lower because, run from its own worktree, it drove neither the VIRPIL grip nor the HSS sketch board (writers 3.11% against 3.54%). Both builds read about 1% fewer datagrams than were sent (beta.020 1,872 of 1,892 at typical, beta.019 1,880), so that predates this release. Memory up 3 MB |
| beta.021 | 2026-12-26 | 0.23% | 1.26% | 4.48% | 70.2 MB | not measured | No regression. The MCDU is sent about half of what it was, 99 reports a second at typical against beta.016's 192, since its layout goes only when it changes (#204). Typical and stress read lower than beta.020's 1.97% and 5.91%, which that fits, but beta.020 was not rebuilt and run the same day, so how much is the machine is not known. The haptics thread now checks its profile file for changes every half second, with no change at idle. Longest pass 25 ms at typical and 6 ms in stress, so the 160 ms pass (#190) did not show. 1,864 of 1,892 datagrams read at typical, about as beta.020. No joystick with a grip motor was connected |

- **beta.005's two memory figures differ** because the first is a
  development build before release, and the second is the release build.
  Compare memory down the 2026-10-04 column only.
- **Stress moves by about 0.2% between passes** of builds that change
  nothing per frame, as beta.004 to beta.005 shows, so a difference that
  size is not a change.

## A controller button as the page modifier

With a controller button as the page modifier, the daemon keeps that
controller open through DirectInput, and DirectInput reads every report
the controller sends on a thread of its own for as long as it is open.
That is the cost of any program reading a controller, not of the daemon:
measured on beta.009 with button 6 on a MOZA AB9 FFB base, which reports
constantly, it added about 2.5% of one core in every scenario, idle
included. Since beta.011 the controller is open only while a panel with
page keys is driven, so waiting for DCS no longer pays it. Not measured
again.

| Scenario, beta.009 | Ctrl | MOZA AB9 button |
|---|---|---|
| idle | 0.45% | 3.32% |
| typical | 1.41% | 4.25% |
| stress | 4.38% | 7.17% |

- **The daemon's own part is nothing.** Its `modifier` thread, which then
  looked for a missing controller every 2 s, read 0.002%, and now looks
  only when Windows says a controller came or went. The rest is Windows'
  threads, which read 0% with Ctrl.
- **Other controllers will differ.** A stick that only reports when
  something moves should cost less than a force feedback base; none has
  been measured.
- **A keyboard modifier costs nothing extra**, so Ctrl, Shift or Alt is the
  choice for the lowest CPU.

## Other CPUs

Estimated, not measured: the only machine measured is the i9-12900KF above.

| Scenario | i9-12900KF, measured | i5-12400F, estimated |
|---|---|---|
| idle | 0.23% | about 0.3% |
| typical | 1.26% | about 1.5% |
| stress | 4.48% | about 5.4% |

- **How.** The daemon's threads each do a little, on whichever core is
  free, and none comes near filling one, so what it costs follows how fast a
  single core is, not how many there are. Both chips have the same P-cores
  (Golden Cove), and the 12400F boosts to 4.4 GHz against the 12900KF's 5.1,
  so the same work takes about 1.16 times as long. The estimate is the
  measured figure times 1.2.
- **Measured on P-cores, which is what the 12400F has.** The 12900KF also
  has slower E-cores, which the 12400F does not. Pinned to the P-cores
  (`--affinity 0xff`), a pass matched the unpinned ones, so Windows already
  runs the daemon on P-cores. Pinned to the E-cores (`--affinity 0xff00`) it
  cost about 1.5 times as much at stress, which is about the most an older
  or slower core would add.
- **Not counted.** The 12400F has 18 MB of L3 cache against 30 MB, and runs
  hotter when DCS loads it. Neither should matter much at these loads, but
  neither has been checked.

## The editor

The editor idle with a profile open, measured across its whole process tree
after 10 seconds, on 2026-09-18.

| Process | Private memory |
|---|---|
| editor | 4.1 MB |
| msedgewebview2.exe (6 processes) | 161.2 MB |
| **Total** | **165.3 MB** |

Idle CPU was 0%.

Adding up the working sets gives 344 MB, but that overcounts: the WebView2
processes share their DLL pages, and each process's working set counts them
again. Private memory is the fair figure. WebView2's cost comes with Tauri and
does not depend on what the editor does.

## Install size

From the 1.0.0-beta.021 preview build of 2026-12-15 (1cce8af), installed per
user.

| Part | Size |
|---|---|
| The installer | 5.4 MB |
| `DCS Signal Converter.exe`, the editor with its frontend embedded | 14.9 MB |
| `dcs-signal.exe`, the daemon | 7.0 MB |
| `data`: devices, displays, MCDU fonts, haptics, default profiles and pages | 4.1 MB |
| The optional DCS scripts, the hook and the uninstaller | 0.5 MB |
| **Installed, `%LOCALAPPDATA%\DCS Signal Converter`** | **about 27 MB** |
| The catalogue, built on first run in `Saved Games\DCS Signal Converter` | about 10 MB |

- **The catalogue is not shipped.** It is generated from the DCS-BIOS
  installed on each machine, so it holds exactly the outputs that release has
  (see STATUS.md). The daemon and the editor both build it
  when it is missing or out of date, so it needs nothing else installed.
- **WebView2** is not counted. It ships with Windows 11. On Windows 10 machines
  without it, the NSIS bootstrapper downloads about 2 MB, and the runtime then
  takes about 150 MB of its own.

## Reproducing

```powershell
cargo build --release --bin dcs-signal
python tools/bench_daemon.py                  # all three scenarios, 30 s each
python tools/bench_daemon.py --seconds 60     # the tables above
python tools/bench_daemon.py --scenario stress
python tools/bench_daemon.py --module F-16C_50 --aircraft F-16C_50
python tools/bench_daemon.py --module Mosquito --aircraft MosquitoFBMkVI
python tools/bench_daemon.py --affinity 0xff  # P-cores only on a 12900K
python tools/bench_daemon.py --exe ..\dsc-baseline\target\release\dcs-signal.exe
```

The last line measures another build, such as the commit before a change,
checked out with `git worktree add ..\dsc-baseline <commit>` and built
there, so the two are measured by the same script.

The daemon reads `data/` from the folder the script is in, so when a release
changes the shape of `data/`, such as beta.020's `usb_pid` list, an older
build exits at once with `--exe`. Run that build's own script from its
worktree instead: `cd ..\dsc-baseline; python tools/bench_daemon.py`. Remove
the worktree afterwards (`git worktree remove --force ..\dsc-baseline`); its
build alone is about 700 MB.

The tool needs only the Python standard library, and DCS does not need to be
running. It plays the synthetic stream onto 239.255.50.10:5010 from the
generated catalogue, starts the daemon, which drives the panels, with its
output sent to NUL and its log to a temporary folder, and samples it with
`QueryProcessCycleTime`, `QueryThreadCycleTime` and `GetProcessMemoryInfo`.
The second table it prints splits the CPU between the main loop, the panel
writers (`write <device>`), the page key readers (`keys <device>`) and
Windows' own threads. The
third compares the datagrams it sent with those the daemon read, and a
fourth says what each panel was sent, read from the daemon's
status lines before its log is deleted.

- **Plug the panels in, and expect them to light.** With none connected
  the daemon has nothing to drive and exits. Lamps and screens show random
  values during typical and stress and are cleared at the end.
- **Close other DCS-BIOS clients first.** Anything else reading the multicast
  group, such as `dcs-signal listen` or the editor's learn mode, sees the
  synthetic stream too.
- **Close other work.** Browsers, chat and anything else that can be closed.
  A build or a video in the background still skews the figures, even
  counted in cycles, and before-and-after comparisons are only fair when
  both ran on the same quiet machine.
- **Stop the editor's daemon first.** Only one daemon can hold the
  panels, and a run that finds another exits at once.

The editor figures were taken by hand. The tool does not measure the editor.
