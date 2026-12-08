# Changelog

What changed in the release being prepared, for the people running it. Only
the current version is kept here: the release pipeline puts this section at
the top of that release's notes, and each earlier release already carries its
own. Anything written here reaches users; development detail belongs in
[docs/STATUS.md](docs/STATUS.md) instead.

**When a shipped profile changes**, say so here and name the rows. An update
never rewrites anything you have changed: a lamp row, a display field, or a
setting such as which panel follows which. Anything still exactly as it was
shipped to you is brought up to the new one for you. A fix to something
you have touched only reaches you if you reset it, and you cannot decide to
unless this says what moved.

## 1.0.0-beta.019

### Added

- **VIRPIL Controls devices.** Add one under **User Devices** with the type
  VIRPIL Controls device, and say what each of its LEDs lights: the board
  it is on, its LED number (as VIRPIL's `VPC_LED_Control.exe` numbers them)
  and its colour, green unless you pick another. Its backlights then follow
  each profile's other backlights, dimming in three steps. Each device is
  found by its serial number, so two of the same model work side by side,
  in any USB port. When the converter stops, every LED goes back to the
  colours saved in VPC.
- **A light's colour can follow the cockpit.** On a VIRPIL light, each group
  of conditions in a profile can name a colour, so an RGB button can be red
  for a caution, green for the gear and dark otherwise. Between groups
  holding at once, the one listed first wins. Pick it in the editor beside
  "While this holds, the lamp is"; a light left at the lamp's colour shows
  the one set in User Devices, and a lamp matching another keeps its own.
- **WinWing airliner panels: FCU-32 with or without its EFIS-32s, PAP-3,
  AGP-32, PDC-3N (L and R) and RMP-32 (L, R and C).** Their lamps can be
  bound like any other panel's: the backlights, the autopilot, EFIS, gear,
  brake and radio indicators. Their displays stay dark for now. None has
  been tried on a real panel here yet; the lamp layout comes from Landre's
  WCtrlDcsBiosBridge, so please report anything that lights the wrong lamp.
  Every shipped profile has gained rows for them: backlights follow the
  profile's other backlights, each indicator brightness is held at full,
  and the indicators themselves are left for you to bind. An RMP-32 under
  its R or C name copies the L one, as the MFDs do.

### Changed

- **La-7: the MFD L and R follow the MFD C**, as they do in every other
  profile. The La-7 shipped without that, so each MFD ran on its own rows.
  If you have not changed which panel follows which in your La-7 profile,
  the update sets it for you.

### Security

- **Dependency security updates.** Two libraries the app is built on had
  security advisories published against them (RUSTSEC-2026-0592 in `url`
  and RUSTSEC-2026-0594 in `cookie`), and both are updated to their fixed
  versions. Neither could be reached from the app: it only loads its own
  pages, and the second applies only to systems other than Windows. Every
  change to the code and every release is now checked against the public
  advisory databases before it is tested or built, and a check runs each
  week for advisories newly published against the libraries the app
  already uses.
