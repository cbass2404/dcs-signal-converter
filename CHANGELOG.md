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

## 1.0.0-beta.018

### Updating

- **Updating from 1.0.0-beta.012 or earlier.** Your profiles and pages are
  kept as you have them, and gain what is new in this release, but a shipped
  row you never changed is not brought up to date this once, and a shipped
  page you deleted comes back. From the next release on, updates work as
  they always have. To take a shipped profile exactly as it ships now, reset
  it in the editor. Anyone on 1.0.0-beta.013 or later is not affected.

### Panels

- **Boards running a DCS-BIOS Arduino sketch.** A board already flashed with a
  DCS-BIOS sketch, such as a Hornet Sim Shop panel, can be added without
  reflashing it: User Devices, beside New profile, then New device. Pick the
  board, which comes named as it calls itself over USB when it does (change it
  if you like), and add each light it has, either by choosing the aircraft and
  signal its sketch was built for, which fills in the address, or by typing
  the address. Learn sits beside the signal search, as in a profile, and
  watches the aircraft you chose for that light: with DCS running, move the
  control or trigger the lamp in the cockpit and pick it from the list. Its
  lights are then bound in each profile like any panel's, so a board built
  for one aircraft lights in all of them. A light chosen from an
  aircraft's signal starts out reading that signal in that aircraft's
  profiles, so a board built for the Hornet works in the Hornet as soon as it
  is added. In every other profile, a light marked Backlight starts out
  following whatever most of that profile's backlights follow, so the board
  dims with the rest of the pit from the start. Boards you add are listed in User Devices, where the
  pencil edits one (its name, and lights added, removed or changed, with
  every profile's bindings kept; a light pointed at another signal moves its
  row along with it, unless you have changed that row) and the trash can removes it, and on each
  profile under Active User Devices. Adding, editing or removing one restarts
  the converter if it is running, so the panels blink once. The converter
  takes DCSBIOSBridge's place on the port, so close DCSBIOSBridge, or take the
  board out of it, first. Switches on the board are not passed to DCS yet.
