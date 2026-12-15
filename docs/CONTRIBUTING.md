# Contributing

**A question, or not sure whether it is a bug?** Ask in #help on the
[Discord](https://discord.gg/smc3rAzphE). The **?** in the editor's header
opens it too, beside the language guide and the issue forms. This page is for
what comes after: a bug you are sure of, a device to add, or a feature.

The most useful thing you can send is evidence from your own hardware: what a
panel calls itself, which buttons it reports, and what its maker's software
writes to it. Most of the hardware this project drives was added from exactly
that, and nothing gets added from guesses. Everything below uses the
`dcs-signal` command the installer puts on your PC. Open PowerShell and go to
its folder first:

```powershell
cd "$env:LOCALAPPDATA\DCS Signal Converter"
```

PowerShell runs a program from the current folder only with `.\` in front, so
each command below starts `.\dcs-signal`.

Every command on this page only reads. None of them sends anything to a panel
or changes a file outside the one it says it writes.

- [Reporting a bug](#reporting-a-bug)
- [A WinWing device that is not supported yet](#a-winwing-device-that-is-not-supported-yet)
- [A device from another maker](#a-device-from-another-maker)
- [A wrong light in a shipped profile](#a-wrong-light-in-a-shipped-profile)
- [Asking for a feature](#asking-for-a-feature)
- [Devices you add yourself](#devices-you-add-yourself)

## Reporting a bug

Use the **Bug report** form on the
[issues page](https://github.com/cbass2404/dcs-signal-converter/issues/new/choose).
It asks for the version (`dcs-signal --version`, or the bar at the foot of the
editor), the aircraft, and the session log:

```text
Saved Games\DCS\Logs\dcs-signal.log
```

The converter writes it every time it starts, beside DCS's own `dcs.log`, and
it is the whole account of what it read and what it sent the panels. The
session before it is kept as `dcs-signal.log.bak` and the one before that is
deleted, so if the flight that went wrong was two flights ago it is gone: send
it while it is still there. What is in it, and how to read it, is in
[CLI.md](CLI.md#the-session-log).

## A WinWing device that is not supported yet

Use the **New device** form. It needs three things.

**1. What it is.** With the device plugged in:

```powershell
.\dcs-signal devices
```

Copy everything it prints. A WinWing device shows its PID (`pid 0xbf05`) even
when the converter cannot drive it yet.

**2. Its buttons.** Press every key, switch and knob position once, in order:

```powershell
.\dcs-signal buttons --pid 0xbf05 --seconds 120
```

Use your device's PID from step 1. Say in the issue which key you pressed
first, so the numbers can be matched to the panel.

**3. What SimAppPro writes to its lights.** This is the step that matters
most. SimAppPro can log every message it sends a panel, and one recording of
it working each light settles which light is which, how bright it goes, and
how it is addressed.

1. Close SimAppPro completely, including its tray icon.
2. Open `%APPDATA%\SimAppPro\config.json` in Notepad and add
   `"HIDLog": true,` after the opening `{`. Save it.
3. Start the capture. It writes `simapppro-capture.txt` in the folder you run
   it from, and runs until Ctrl-C:

   ```powershell
   .\dcs-signal simapppro-capture
   ```

4. Start SimAppPro. Go to the device's page and work each light one at a time,
   in order: on, off, then any brightness slider from low to high. Write the
   order down as you go.
5. Press Ctrl-C in the terminal. Attach `simapppro-capture.txt` and your list
   to the issue.
6. Set `"HIDLog"` back to `false`, or remove the line. The log grows very
   quickly while it is on.

The capture is needed because SimAppPro's own log overwrites itself in under a
minute with a few panels connected; the command keeps everything but the
joystick readings as it goes. If it says the HID log is off, SimAppPro was
started before the setting was saved: it reads the setting only when it starts.

## A device from another maker

Use the **New device** form. Different makers' panels speak different
protocols, so this starts with what the device is:

```powershell
.\dcs-signal controllers --seconds 60
```

It lists every game controller with its USB vendor and product ids
(`vid 0x4098  pid 0xbf05`), then prints each button as you press it. Copy the
list, and the lines for your device's buttons. Add the maker's name, a link to
the product page, and what the maker's own software can do with its lights.
If the maker publishes a protocol or SDK, link it: that is the fastest way in.

## A wrong light in a shipped profile

Use the **Bug report** form, and say which aircraft, which lamp, and what it
does compared with the cockpit. To name the cockpit control it should follow,
run this with DCS in the cockpit and flip the control a few times:

```powershell
.\dcs-signal learn --seconds 10
```

Paste the lines that moved. You can rebind any lamp yourself in the editor;
the report is so the shipped profile is right for everyone.

## Asking for a feature

Use the **Feature request** form. Say what you want to happen in the cockpit
or on the panel, not how it should be built, and which aircraft and devices it
is for.

## Devices you add yourself

Boards running a DCS-BIOS Arduino sketch and VIRPIL devices are added in the
editor under **User Devices**, by you, for your own unit. There is nothing to
report for them to be supported: a sketch cannot describe itself, and a VIRPIL
device's lights are whatever you configured in it. If adding one goes wrong,
that is a bug report.
