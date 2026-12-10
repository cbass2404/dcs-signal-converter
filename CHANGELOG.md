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

## 1.0.0-beta.020

### Added

- **The converter tells you when a new release is out.** Each time it starts
  with DCS it asks GitHub once, and if a newer release is out, a Windows
  notification says so after DCS closes, once you are back on the desktop.
  **View release** opens its page, **Later** (or ignoring it) asks again
  next time, and **Skip this release** stays quiet about that one until a
  newer release comes out. Nothing is downloaded for you. To stop the
  converter contacting GitHub at all, set **New releases** to **Don't
  check** in Settings.
- **The C-130J's CNI-MU screens on the MCDU.** DCS-BIOS does not export the
  text on the C-130J's three CNI-MUs, so an optional tool reads it inside DCS
  and sends it the way DCS-BIOS would. Tick **C-130J CNI-MU screens** under
  the installer's optional DCS scripts, then add the one line it shows you to
  `Export.lua`; there is a button to copy it, and the installer never edits
  that file. The C-130J-30 profile gains a page for each CNI-MU on every MCDU
  name: the pilot's on page key 1, the copilot's on 2 and the augmented
  crew's on 3, so hold Ctrl and press LSK 1L, 2L or 3L to switch. Selected
  fields draw inverse and large text draws large, as on the CNI-MU.
  Uninstalling removes the tool; its line in `Export.lua` is yours to delete.
- **Throttle grip vibration, without SimAppPro.** WinWing throttle grips
  with a vibration motor, such as the F-15EX handles on the Orion Throttle
  Base II, shake for gear in transit, touchdown, the cannon, weapon release,
  speedbrakes and high AoA, as SimAppPro's own stock profile does. Two
  effects are new: a gentle buffet while the gear is down in flight, so a
  gear left down after takeoff is felt, and a light shake in turbulence.
  Effects never add up, so the grip never shakes harder than its strongest
  one. Tick **Throttle grip vibration** under the installer's optional DCS
  scripts, then add the one line it shows you to `Export.lua`. Each
  aircraft's profile picks what plays in **Grip vibration**, in the
  throttle's section of the editor: fixed wing, rotary (the same without the
  gear buffet, for helicopters whose wheels never retract), a curve file of
  your own, such as one made in SimAppPro, or off. Helicopters with fixed
  gear ship on rotary; the Mi-24P, the Ka-50 and every aeroplane ship on
  fixed wing. Close SimAppPro or turn off its vibration, or both drive the
  motors. The F15 HANDLE R and the ViperAce Throttle Grip Metal 2 are
  included untested; please report how they behave.
- **The C-130J draws its MCDU pages in its own font, 25 characters wide.**
  The CNI-MU is 25 across, so on a C-130J the MCDU screen is too, and its
  pages number their cells on that width: row 2 starts at cell 25, not 24.
  If you built your own C-130J MCDU page, its fields after the first row
  will sit one cell further left for each row; move them in the editor.
  Every other aircraft keeps 24 columns.
- **A highlighting signal can make text big as well as inverse.** Where a
  field's `format` signal marks a character `b`, as DCS-BIOS does for big
  text, that character draws in the large font even on a piece set to small.

### Changed

- **Updating keeps your taskbar pin.** When the installer finds an older
  release installed, it now picks **Do not uninstall** for you. Uninstalling
  first unpinned the app from the taskbar on every update; installing over
  the old release still clears everything it shipped.
- **The Orion Throttle Base II keeps its lights when you change grips.** Its
  USB id changes with the grips fitted, and the converter knew it only with
  both F-15EX handles on. It now knows it with any grips, or none. Removing a
  grip takes effect at once. After fitting one, unplug the throttle's USB
  cable and plug it back in: until then the throttle stops answering, in
  SimAppPro too.
