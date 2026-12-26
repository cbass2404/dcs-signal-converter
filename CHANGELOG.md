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

## 1.0.0

### Changed

- **F-5E-3: the Takeoff panel follows the aircraft.** LEFT, RIGHT and NOSE
  follow the gear position lights, the gear handle light comes on with the
  gear warning lamp, and HOOK with the hook warning lamp. Backlights now
  follow the console lights knob instead of staying at full. Rows changed:
  the CarrierAce MFD C panel backlight, and the Takeoff panel's Landing gear,
  NOSE, LEFT, RIGHT and HOOK.
- **C-101: the Takeoff panel follows the aircraft.** LEFT, RIGHT and NOSE
  light while that wheel has weight on it, and the gear handle light comes
  on with the gear transition light. FLAPS lights while the flap selector is
  off UP, and HALF and FULL follow it at its middle and down positions.
  Flaps and backlights follow whichever seat you are in, front or back, and
  backlights now follow that seat's console lights knob instead of staying
  at full. Rows changed: the CarrierAce MFD C panel backlight, and the
  Takeoff panel's Landing gear, FLAPS, NOSE, FULL, RIGHT, LEFT and HALF.
