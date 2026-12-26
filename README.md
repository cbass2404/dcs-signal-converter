# DCS Signal Converter

**Your sim cockpit panels, lit by the cockpit you are actually sitting in.**

Gear lamps that follow the gear. A Master Caution that comes on when the jet's
does. Panel backlights that can dim with the cockpit's console knob. The Hornet UFC
showing the Hornet UFC, the Viper's DED on the ICP, the A-10C's CDU on your
MCDU screen, and more.

Jump into a Hornet and the panels follow the Hornet. Switch to an Apache and they
follow the Apache. Quit DCS and they go dark, so nothing is left lit.

No vendor app needs to be running, and there is no alt-tabbing to one when
you change aircraft.

- Starts with DCS on its own. Nothing to remember before a flight.
- Every lamp is yours to reassign in a point-and-click editor, per aircraft.
- Runs unelevated. No DCS, DCS-BIOS or vendor software file is modified.
- DCS-BIOS is required. It is where every signal comes from.

> **Beta.** Flown daily on the author's panels, but the USB protocol was
> reverse-engineered and the installer is new, so treat it as community software
> rather than a vendor feature. Bug reports welcome, and questions are answered on
> the [Discord](https://discord.gg/smc3rAzphE) or the [DCS forum thread](https://forum.dcs.world/topic/392602-dcs-signal-converter-panel-lights-custom-screens/).

An independent project. It is not made, endorsed or supported by WinWing or
any other panel maker; their names appear here only to say which hardware it
drives.

---

## Contents

**Getting it running**

- [What it drives](#what-it-drives), the panels and aircraft it ships for
- [Setup](#setup), start here
  - [1. Install DCS-BIOS](#1-install-dcs-bios)
  - [2. Install](#2-install)
  - [3. Fly](#3-fly)
  - [4. Make it yours](#4-make-it-yours), the profile editor
- [Updating and uninstalling](#updating-and-uninstalling)
- [Troubleshooting](#troubleshooting), something is not working

**Background**, none of this is needed to use the tool

- [How it works](#how-it-works)
- [Command line](#command-line), running it by hand
- [Running from source](#running-from-source)
- [Further reading](#further-reading), the detailed docs
- [License](#license)

**Supporting it**

- [Support the Project](#-support-the-project), it is free, but coffee helps

---

## What it drives

**WinWing panels.** Any of these that are plugged in, including the same
hardware sold as WinCtrl. Panels that are not are skipped, and
a profile can bind one you do not own without harm.

- PTO2 (take-off panel 2)
- Orion Throttle Base II
- CarrierAce UFC + HUD, and the newer UFC 2 + HUD
- ViperAce ICP
- CarrierAce MFD (L, C and R)
- Orion Combat Rudder Pedals
- ViperAce joystick grip with the Shaker Kit, for its vibration: it has no
  lights. Tried on an Orion Joystick Base 2, not yet on a WinWing Joystick
  Base 1 or 2
- MCDU (Captain, Co-Pilot and Observer)
- PFP-3N, PFP-7 and PFP-4 (Captain, Co-Pilot and Observer), not yet tried on
  a real panel here
- FCU-32 with or without its EFIS-32s, PAP-3, AGP-32, PDC-3N (L and R) and
  RMP-32 (L, R and C): lamps only, not yet tried on a real panel here

Which lamps each one has is in [docs/PROTOCOL-WINCTRL.md](docs/PROTOCOL-WINCTRL.md).

**Total Controls Apache MPDs** (left, right and center). The frame backlight
follows the cockpit's lighting like the other panels' backlights. The frame
has four steps, off, dim, medium and full, so a dimmer moves it in steps,
about half a second after the knob stops. More in
[docs/PROTOCOL-TC.md](docs/PROTOCOL-TC.md).

**Boards running a DCS-BIOS Arduino sketch.** A board already flashed with a
DCS-BIOS sketch, such as a Hornet Sim Shop panel, works without reflashing.
Add it in the editor under **User Devices**, beside New profile, and say which
signal each of its lights listens to; it is then bound in every profile like
any panel. The converter takes DCSBIOSBridge's place on the board's port, so
close DCSBIOSBridge, or take the board out of it, first. Its switches are not
passed to DCS yet. More in [docs/CONFIG.md](docs/CONFIG.md#user-devices).

**VIRPIL Controls devices.** A grip, control panel or throttle with LEDs.
Add it in the editor under **User Devices** with the type VIRPIL Controls
device, and say what each LED lights: its board and LED number, as VIRPIL's
`VPC_LED_Control.exe` numbers them, and its colour. Backlights then follow
each profile's other backlights, dimming in three steps, and an RGB button
can change colour with the cockpit. Each device is found by its serial
number, so two of the same model work side by side. When the converter
stops, every LED goes back to the colours saved in VPC. More in
[docs/CONFIG.md](docs/CONFIG.md#virpil-controls-devices).

**Kneeboard CDU.** No CDU of your own? The converter draws the MCDU's screen
in [OpenKneeboard](https://openkneeboard.com) (1.10 or later), or in a
browser on the same PC, with its own six page slots. Turn it on in a profile
and its section in the editor shows the file to add to OpenKneeboard as a
**Single file** tab, with a **Copy** button.

**Aircraft.** A profile ships for each of these. Any other aircraft gets a blank
starter profile the first time you fly it, ready to fill in with the
[editor](#4-make-it-yours).

| Profile        | Covers                                                                             |
| -------------- | ---------------------------------------------------------------------------------- |
| A-10C          | A-10C                                                                              |
| A-10C2         | A-10C II                                                                           |
| A-29B          | A-29B                                                                              |
| A-4E-C         | A-4E-C                                                                             |
| AH-64D         | AH-64D                                                                             |
| AH-6J          | AH-6J                                                                              |
| AJS37          | AJS37 Viggen                                                                       |
| Alphajet       | Alpha Jet                                                                          |
| AV8BNA         | AV-8B Night Attack                                                                 |
| Bf-109K-4      | Bf 109 K-4                                                                         |
| C-101          | C-101CC, C-101EB                                                                   |
| C-130J-30      | C-130J-30                                                                          |
| CH-47Fbl1      | CH-47F                                                                             |
| Christen Eagle II | Christen Eagle II                                                               |
| Edge540        | Edge 540, Extra 330SR                                                              |
| F-14           | F-14A, F-14B                                                                       |
| F-14BU         | F-14B (Upgrade)                                                                    |
| F-15ESE        | F-15E                                                                              |
| F-16           | F-16C, F-16D and variants, F-16I                                                   |
| F-22A          | The F-22A mod                                                                      |
| F-4E-45MC      | F-4E                                                                               |
| F-5E-3         | F-5E                                                                               |
| F-86F Sabre    | F-86F Sabre                                                                        |
| F4U-1D         | F4U-1D, F4U-1D clipped wing                                                        |
| FA-18          | F/A-18C, and the EA-18G, E and F mods                                              |
| FW-190A8       | Fw 190 A-8                                                                         |
| FW-190D9       | Fw 190 D-9                                                                         |
| I-16           | I-16                                                                               |
| JF-17          | JF-17                                                                              |
| Ka-50          | Ka-50, Ka-50 III                                                                   |
| L-39           | L-39C, L-39ZA                                                                      |
| La-7           | La-7                                                                               |
| M-2000C        | Mirage 2000C, 2000D                                                                |
| MB-339         | The MB-339A and MB-339A/PAN mods                                                   |
| Mi-24P         | Mi-24P                                                                             |
| Mi-8MT         | Mi-8MT, Mi-8MTV2                                                                   |
| MiG-15bis      | MiG-15bis                                                                          |
| MiG-19P        | MiG-19P                                                                            |
| MiG-21Bis      | MiG-21bis                                                                          |
| MiG-29 Fulcrum | MiG-29 Fulcrum                                                                     |
| MirageF1       | Mirage F1BE, F1CE, F1EE                                                            |
| MosquitoFBMkVI | Mosquito FB Mk VI                                                                  |
| OH-58D         | OH-58D Kiowa Warrior                                                               |
| P-47D-30       | P-47D-30, P-47D-30 (Early)                                                         |
| P-47D-40       | P-47D-40                                                                           |
| P-51D          | P-51D, TF-51D                                                                      |
| SA342          | SA342L, M, Minigun and Mistral                                                     |
| SpitfireLFMkIX | Spitfire LF Mk IX, Spitfire LF Mk IX clipped wing                                  |
| UH-1H          | UH-1H, Bell 47                                                                     |
| UH-60L         | The UH-60L and MH-60R mods                                                         |
| Yak-52         | Yak-52                                                                             |
| FC3            | The Flaming Cliffs aircraft, and the mods and modules with no profile of their own |

The A-10C, AH-64D, CH-47F and F-14B (Upgrade) also put their own CDU on the MCDU
screen, and on a PFP's, which is the same screen. The A-4E-C, AJS37,
Bf 109 K-4, F-16, F/A-18, Mi-8, Mi-24P, MiG-15bis, MiG-21bis, Mosquito and
UH-1H get pages built from their own readings there instead. Each of them
gives the Kneeboard CDU the same pages, turned off until you turn it on.
Some also ship a page for the UFC, the ICP's DED, or both. Every screen is yours to change in the
[editor](#4-make-it-yours): a label you type, a reading beside it, each in the
colour and size you choose. Open a profile to see exactly what it drives.

Every aircraft profile ties every panel backlight to one row, which follows a
cockpit lighting knob, so every panel dims with the cockpit. Point that row at
another knob, or set it to Always on, to change that. Where the aircraft has
no knob DCS-BIOS can read, as in the Flaming Cliffs aircraft, that row holds
a steady brightness instead. The No aircraft profile leaves the panels dark, since
DCS-BIOS sends nothing to follow; set its backlights to Always on if you want
them lit.

---

## Setup

- [ ] [Install DCS-BIOS](#1-install-dcs-bios) into `Saved Games\DCS\Scripts`
- [ ] [Copy the line that ships with DCS-BIOS](#1-install-dcs-bios) into
      `Saved Games\DCS\Scripts\Export.lua`
- [ ] Close DCS
- [ ] [Run the installer](#2-install) from the latest release
- [ ] **C-130J with an MCDU only** [Tick the CNI-MU tool](#2-install) in the
      installer and add the line it shows you to `Export.lua`
- [ ] **Throttle or stick grip with a vibration motor only**
      [Tick grip vibration](#2-install) in the installer and add the line it
      shows you to `Export.lua`
- [ ] [Start DCS and fly](#3-fly)
- [ ] **Optional** [Open the editor](#4-make-it-yours) to change what a lamp does

Five steps, about five minutes. **WinWing's SimAppPro is not needed for any of them**, and
can stay closed.

> **Running WinWing's SimAppPro alongside.** The converter can run with SimAppPro open, but
> SimAppPro must stop driving the same panels. Set the lights on each device in
> SimAppPro not to sync with DCS. For the F-16, set every ICP page selection to
> disabled; for the F/A-18, set every UFC page selection to disabled. Leaving them
> on will not harm your devices, but the two apps will fight over the panels,
> causing extra writes and potentially strange visuals. If you install grip
> vibration, turn off SimAppPro's vibration for the same grips too, or both
> apps drive the motors.

### 1. Install DCS-BIOS

DCS Signal Converter reads the cockpit through
[DCS-BIOS](https://github.com/DCS-Skunkworks/dcs-bios). Without it there is nothing
to read and nothing lights. Install it as its own instructions say, into
`Saved Games\DCS\Scripts`, then copy the line that ships with it into
`Saved Games\DCS\Scripts\Export.lua`. That line is what makes DCS load it, so
without it DCS-BIOS is installed and sending nothing.

**Stable or nightly both work.** The shipped profiles were written against a
DCS-BIOS nightly. On a stable release everything works except any lamps and
fields that need a newer DCS-BIOS than it has. The editor names any that are
affected, and they come back on their own when you update DCS-BIOS.

### 2. Install

**Download `DCS-Signal-Converter-<version>-setup.exe` from the
[latest release](../../releases/latest) and run it.** That is the whole install.

- It installs for your Windows user only, so there is no administrator prompt.
- It finds where DCS saves its settings and puts a small hook in
  `Saved Games\DCS\Scripts\Hooks`, so the converter starts with DCS.
- If it cannot be sure of the DCS folder, for example you run a DCS variant, it
  asks you to pick it rather than guess.
- It asks where to keep your profiles. The default,
  `Saved Games\DCS Signal Converter`, is fine for almost everyone.
- It offers two optional DCS scripts, for what DCS-BIOS does not export. Tick
  only the ones you need. For each, setup shows one line to add to
  `Export.lua`, with a button to copy it; it never edits that file itself.
  - **C-130J CNI-MU screens**, if you fly the C-130J with an MCDU.
    [More on the tool](tools/sources/C-130J-CNI/README.md).
  - **Throttle grip vibration**, if your WinWing throttle or stick grip has a
    vibration motor, such as the F-15EX handles or a ViperAce stick with the
    Shaker Kit. The grip then shakes for gear, touchdown,
    the cannon, weapon release, speedbrakes, high AoA and turbulence, with no
    SimAppPro. Each aircraft's profile picks fixed wing, rotary, one you tuned
    in the editor or off, for the throttle and the stick each, in their sections
    of the editor. [More on it](docs/HAPTICS.md).

**Close DCS first.** DCS reads hooks only when it launches, so a DCS left running
keeps the old hook until you restart it. The installer tells you if it finds DCS
open.

### 3. Fly

Start DCS and fly. That is it.

When a mission starts, the hook launches the converter in the background. Within a
second or two of the cockpit loading it picks the profile for your aircraft and
sets every lamp to match the cockpit as it stands, then follows it from there.

- **Start it whenever you like.** Joining mid-mission, or switching slots, needs
  nothing restarted. The panels catch up within a couple of seconds.
- **Leave the mission** and the panels go dark about 20 seconds later. Quit DCS
  and the converter quits too.
- **It clears up after a crash.** If DCS dies, the converter notices the silence,
  clears the panels and exits on its own.

To check it is working, fly one of the [shipped aircraft](#what-it-drives) and put
the gear down, or watch the panel backlights come up as the cockpit loads. If nothing moves, see
[Troubleshooting](#troubleshooting).

### 4. Make it yours

Open **DCS Signal Converter** from the Start Menu. This is the profile editor. You
only need it to change something; the converter flies without it.

It lists every profile, and inside each one every lamp on every panel, one section
per panel, whether or not that panel is plugged in.

**Changing a lamp** is usually one step: type three letters of a signal and pick
it, and the test is filled in to suit the signal and the lamp. There are four ways
to drive a lamp, and the editor offers each only where it can mean something:

| Button                     | What it does                                                |
| -------------------------- | ----------------------------------------------------------- |
| **+ Add condition (and)**  | Another test that must _also_ hold.                         |
| **+ Add alternative (or)** | Another way to light the lamp, such as from the other seat. |
| **Always on**              | Lit whenever the aircraft is loaded, or a fixed brightness. |
| **Match another lamp**     | Follow another dimmer, on this panel or another one.        |

**Do not know what a switch is called?** Press **Learn** beside the signal box,
flip the switch in the cockpit, and what you just moved is at the top of the list.
Click it to bind it. Learn only listens while its panel is open and never sends
anything to DCS or to the panels, so it is safe mid-mission.

**Changes take effect in flight.** Save, and the running converter picks the
profile up within about a second. Edit a lamp, save, and watch it change on the
panel without leaving the cockpit.

A few more things the editor does:

- **Click a profile's row** to open it. Copy to..., Export..., Merge from...,
  Reset and Delete are in the **⋯** menu at the end of the row.
- **New profile** starts one for an aircraft that has none, blank or copied from a
  related one. **Copy to...** copies an existing profile to other aircraft, which
  is how the Hornet profile serves the Super Hornet mod.
- **Rename** a profile with the pencil beside its name. Two profiles cannot
  share a name, since the name is all the list shows.
- **Export...** saves a copy of a profile anywhere you choose, to share it, with
  any grip vibration profile of your own that it plays.
  **Import profile...**, under the gear, brings one in. It is checked first, and refused if it would not
  load here. If it is for an aircraft another profile flies, you are asked
  before the aircraft moves, and asked again before a profile left with no
  aircraft is deleted. Saying no to the delete cancels the import. Or merge it
  into a profile you already have for the same module, taking only the panels'
  lights and the page slots you tick. **Merge from...** does the same between
  two of your own profiles, such as the F-14 and F-14BU.
- **Delete** removes a profile. If that leaves an aircraft with no profile, you
  choose which profile takes it, so splitting a profile and deleting a half
  gives its aircraft back.
- **Put your own text on a screen.** Open a page with **Edit page** or
  **New page** (see Pages, below). Where an aircraft leaves rows free, or has
  no CDU of its own, a row is yours. Start one with `+ text` for characters you
  type or `+ a reading` for a cockpit signal, then add more pieces to it: a
  field is a chain drawn end to end, and each piece takes its own colour and
  size, so a row can read `RALT` small and red with the altimeter beside it.
  `+ a gap` inside a field draws nothing and takes whatever the rest of the row
  leaves, which is how you put one piece at each end of a line without counting
  the blanks. The editor draws the row in the font the panel will use and says
  how many cells it needs.
- **`+ a rule`** draws a line across a row, for a page that does not fill the
  glass, and can carry a label in the middle naming what it divides. The rule
  and the label each take their own colour. The A-4E-C, A-10C, AH-64D, AJS37,
  Bf 109 K-4, F-16, Mi-8, Mi-24P, MiG-15bis, MiG-21bis, Mosquito and UH-1H
  MCDU pages ship with one.
- **Pages.** Every screen shows pages: the MCDU, the UFC, the ICP's DED and
  the Kneeboard CDU each have six slots, each showing a page, a blank
  screen, or nothing. In flight, hold Ctrl and press a page key to swap the
  screen to that slot's page: LSK 1L to 6L on the MCDU, A/P, IFF, TCN, ILS,
  D/N and BCN on the UFC, COM 1, COM 2, IFF, LIST, A-A and A-G on the ICP,
  and 1 to 6 on the keyboard's top row for the Kneeboard CDU. DCS still sees
  the press, so keep Ctrl with those keys unbound there, or pick Shift, Alt
  or a button on any of your controllers in Settings.
- **Settings**, the gear at the top of the Profiles page, picks the window's
  theme, the key or controller button held to swap pages and whether the
  converter tells you about new releases, and holds
  Import profile... and Manage Converter.
- **Manage Converter**, under the gear, is for the rare times the converter
  needs restarting. Saving a profile is not one of them. See below.
- **Reset** puts a profile back to the shipped one, its aircraft's shipped
  pages included; pages you made yourself are kept. **Reset this lamp**,
  **Reset this field** and **Reset page** do the same for one lamp, one
  field of a shipped page, or a whole shipped page. **Undo unsaved changes** puts one lamp or field back the way it was
  last saved. Each shows you what it will put back before it does.
- **Drive this panel** per panel. Untick it and the profile leaves that panel
  alone entirely, so another program can have it.
- **Problems** in red stop a save until they are fixed. **Cautions** in yellow are
  about a profile that works but probably not as meant, and never stop a save.

**What every setting means**, with examples you can try in the browser, is in
[the profile language guide](https://cbass2404.github.io/dcs-signal-converter/language.html),
also opened from the **?** in the editor's header, beside the Discord and the issue forms. The full profile model and the
reasons behind each rule are in [docs/CONFIG.md](docs/CONFIG.md).

---

## Updating and uninstalling

**Updates.** When a newer release is out, a Windows notification says so after
you close DCS, with **View release**, **Later** and **Skip this release**. Later,
or ignoring it, asks again next time; Skip stays quiet until the release after
that. To stop the converter checking GitHub at all, set **New releases** to
**Don't check** in Settings. The editor also shows a bar at the foot of the
window linking to the release.

To update, download the new installer and run it with DCS closed. When it asks,
keep **Do not uninstall**, which it picks for you: your folders are remembered,
nothing it asked before is asked again, and a taskbar pin stays pinned.

**Your changes are kept.** An update adds new profiles and rows for new panels on
its own, but never rewrites a lamp you have changed. When a release fixes a
shipped lamp, its release notes say so, and you choose whether to reset that lamp
to pick up the fix.

**Fields on a shipped page are the one exception, and only where you have not
touched them.** A field still exactly as it shipped is corrected for you, so a
fix to a shipped page arrives without you doing anything. Change a field in any
way and it is yours: it is left alone. Delete a shipped field and it stays
deleted. The
release notes name every shipped row that moved either way.

**Uninstalling.** From **Settings → Apps**, like any other program. It removes the
program, the DCS hook and the optional DCS scripts you installed. Your
profiles are kept unless you tick **delete app data**. A script's line in
`Export.lua` is yours to delete; the uninstaller shows it to you.

---

## Troubleshooting

**Nothing lights at all.**
Check `Saved Games\DCS\Logs\dcs.log` for `DCS-SIGNAL` lines.

- No lines at all: the hook did not load. Confirm
  `Saved Games\DCS\Scripts\Hooks\dcs-signal-hook.lua` exists, and that you
  restarted DCS after installing.
- `daemon not installed at ...`: the hook points at a folder the converter is not
  in. Run the installer again.
- `daemon launched` but still nothing: the cockpit data is not arriving. DCS-BIOS
  is not installed in `Saved Games\DCS\Scripts`, or a firewall is blocking it.
  [`dcs-signal listen`](docs/CLI.md#other-commands) confirms which in fifteen seconds.

**One lamp is configured but stays dark.**
On the PTO2, most indicators sit under two master lamps, `SL` and `FLAG`, that
work like gates. If a gate is off, every lamp under it stays dark however it is
set. Every shipped profile holds both gates on; check yours in the editor, which
also warns about a gate that goes dark with the console lights off.

**A lamp does the wrong thing.**
Open the aircraft's profile in the editor and use **Learn** to find the switch you
meant. If a shipped profile is wrong, please report it.

**The panels went dark while DCS kept running.**
The converter stopped. The DCS hook starts it when a mission begins and does not
notice that it has gone, so it will not come back until DCS is restarted. Open
the editor, press the gear, then **Manage Converter...** and **Restart**. A panel
plugged in or unplugged while it runs needs no restart: it is picked up and
repainted on its own. **Stop** in that dialog ends the converter and turns off
every lamp and grip motor it drove. **Kill** appears only once a Stop or Restart
has failed, for a converter that will not answer; it cannot clear the panels,
because a killed program runs none of its shutdown.

**The panels stayed lit after DCS closed.**
The panels hold whatever was last sent to them, and the converter did not get to
clear them. Start DCS and a mission, then quit normally, and they clear.

**The editor says some lamps need the DCS-BIOS nightly.**
Your DCS-BIOS is older than the one those lamps were written for. They stay off,
everything else works, and they come back when you update DCS-BIOS. See
[Install DCS-BIOS](#1-install-dcs-bios).

**Something in WinWing's SimAppPro fights it.**
If SimAppPro is running with "Sync with DCS" on, it can drive the same backlights.
Turn that off for each panel, or close SimAppPro. In the Hornet and the Viper
both programs also draw the UFC and the DED; to leave those to SimAppPro, untick
**drive this panel** for that panel in the profile, or set its page slots to
Disabled.

**The C-130J's MCDU screen stays blank.**
Its text comes from the optional CNI-MU tool, not from DCS-BIOS. Run the
installer again with the tool ticked, and check its line is in
`Saved Games\DCS\Scripts\Export.lua`. The
[tool's README](tools/sources/C-130J-CNI/README.md#if-the-screens-stay-blank)
says where it logs.

**A throttle or stick grip does not vibrate.**
Vibration needs the optional grip vibration script. Run the installer again
with it ticked, and check its line is in `Saved Games\DCS\Scripts\Export.lua`.
Then check the aircraft's profile does not have **Grip vibration** set to Off in
that grip's section. **Try**, on any effect under **Edit** beside it, plays the
grip without DCS while the converter runs, so it tells a grip that is not
working from flight data that is not arriving.
[docs/HAPTICS.md](docs/HAPTICS.md#logs) says where both sides log.

**A DCS-BIOS sketch board stays dark.**
Only one program can hold a COM port. If DCSBIOSBridge, or anything else, has
the board's port, the session log says so on an `opening ... on COMn` line.
Close DCSBIOSBridge, or take that board out of it. If the board lights but a
light follows the wrong control, the sketch reads a different signal than the
one you picked: edit the board in **User Devices** and point that light at
the right one.

**A VIRPIL light is the wrong colour, or changes when you press a button.**
VPC's own LED settings also light that LED, so both drive it. Clear that
LED's setting in VPC. A device that stays dark when plugged in
was added from a different unit: each one is matched by its serial number, so
add the new one in **User Devices**.

**Reporting a bug, or asking for a device.** Use the forms on the
[issues page](https://github.com/cbass2404/dcs-signal-converter/issues/new/choose).
[docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) says what each one needs and how
to collect it, including the session log and the captures a new device is
added from.

**Still stuck?** Ask in #help on the [Discord](https://discord.gg/smc3rAzphE), or on the
[DCS forum thread](https://forum.dcs.world/topic/392602-dcs-signal-converter-panel-lights-custom-screens/) if you would rather not join it.

---

## How it works

Everything below is background. You do not need any of it to use the tool.

The panels are ordinary USB HID devices, and HID needs no administrator rights,
so the converter talks to them directly with the same messages their maker's
own software sends.
The cockpit side comes from DCS-BIOS, which is already broadcasting on your
machine, so nothing in DCS is patched.

Its list of cockpit signals is built from the DCS-BIOS you have installed, so it
holds exactly the signals that release has, and it is rebuilt on its own
whenever DCS-BIOS changes.

The DCS hook only ever starts the converter. The converter clears the panels
and exits itself once the DCS-BIOS stream has gone quiet and DCS has closed,
because a hook cannot run when DCS crashes and the panels keep whatever was last
sent to them until something clears them.

The details, and the reasons for each, are in the [further reading](#further-reading).

---

## Command line

The converter is `dcs-signal.exe`, in the install folder. The hook runs it for
you; running it by hand is for checking and tinkering. `dcs-signal --help` lists
every command, and [docs/CLI.md](docs/CLI.md) explains them and how to read the
output.

---

## Running from source

For development. Needs Rust (MSVC toolchain) and, for the editor only, Node.
[docs/STATUS.md](docs/STATUS.md) has the commands, where development stands and
what comes next.

Copy `.env.example` to `.env` and set `env=dev` first. That points the editor
and the daemon at the tracked `data/defaults`, so what you author is what
ships, and nothing you do while developing reaches the profiles you fly.

---

## Further reading

| Document                                                                                    | What is in it                                                        |
| ------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| [Profile language](https://cbass2404.github.io/dcs-signal-converter/language.html) | Every test, reading and page setting, with examples and a dictionary |
| [docs/CLI.md](docs/CLI.md)                                                                  | Running the converter by hand, its flags, and reading its output     |
| [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md)                                                | Reporting a bug, and collecting what a new device is added from      |
| [docs/CONFIG.md](docs/CONFIG.md)                                                            | The profile format, every binding form, and how the editor checks it |
| [docs/PROTOCOL-WINCTRL.md](docs/PROTOCOL-WINCTRL.md)                                                        | WinWing's reverse-engineered HID protocol and every panel's lamp map |
| [docs/PROTOCOL-TC.md](docs/PROTOCOL-TC.md)                                                  | The Total Controls backlight command and why it is written sparingly |
| [docs/PROTOCOL-VIRPIL.md](docs/PROTOCOL-VIRPIL.md)                                          | The VIRPIL LED report, its colour byte and how a light is addressed  |
| [docs/PERFORMANCE.md](docs/PERFORMANCE.md)                                                  | Memory, CPU and install size, and how they were measured             |
| [docs/HAPTICS.md](docs/HAPTICS.md)                                                          | Grip vibration: the flight data script, effects, curves and editing  |
| [docs/SOURCES.md](docs/SOURCES.md)                                                          | Optional tools that send what DCS-BIOS does not, like the C-130J CNI |
| [CHANGELOG.md](CHANGELOG.md)                                                                | What changed in each release, and which shipped profiles moved       |
| [docs/STATUS.md](docs/STATUS.md)                                                            | Development status, verified hardware facts, and what is next        |
| [docs/TODO.md](docs/TODO.md)                                                                | The outstanding work as a checklist, linked into the docs above      |

---

## License

MIT, see [LICENSE](LICENSE). The MCDU screen code and fonts come from other
projects under their own licenses, listed with their full text in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

## ❤️ Support the Project

This utility is free and open source, with no ads and no trackers. If it got your
panels following the cockpit and you back to flying, you can put something in the
tip jar. Entirely optional, every part of this stays free either way.

[![Buy Me A Coffee](https://img.shields.io/badge/Buy_Me_A_Coffee-C25E00?style=for-the-badge&logo=buymeacoffee&logoColor=white)](https://www.buymeacoffee.com/cbass2404)
