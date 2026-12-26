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

## 1.0.0-beta.021

### Added

- **Stick grip vibration on the ViperAce joystick.** The ViperAce EX joystick
  grip's Shaker Kit vibrates with the same effects as the throttle grips, on
  the Orion Joystick Base 2 and WinWing Joystick Base 1 and 2. It is set up
  the same way: tick **Throttle grip vibration** under the installer's
  optional DCS scripts, add the line it shows you to `Export.lua`, and pick
  what plays in **Grip vibration** in the stick's section of the editor. The
  stick has no lights, so it shows no lamps. A ViperAce grip without the
  Shaker Kit looks the same to the converter; set it to off. Tested on the
  Orion Joystick Base 2; if yours is on a Joystick Base 1 or 2, please report
  how it behaves.
- **The throttle and the stick vibrate on their own choice.** **Grip
  vibration** in the stick's section of the editor no longer changes the
  throttle's: play a different profile on each, or turn one off. Nothing
  changes until you choose.
- **No gear buffet on helicopters with fixed gear, whatever they play.** The
  eight that ship on Rotary leave it out even if you pick Fixed wing or a
  custom file for them, because gear that is always down would set it off all
  flight.
- **Adjust the grip vibration in the editor.** **Edit**, beside **Grip
  vibration**, opens the chosen profile with a card for each effect, such as
  cannon, touchdown and gear buffet. Turn it on or off, set how strong it gets,
  and for effects that grow with speed, the speeds where it starts and where it
  is strongest. Save it as a profile of your own, by name, and pick it for any
  aircraft. The shipped profiles are never changed, and each card can be reset
  to them.
- **Try each vibration effect without flying.** Every card has a **Try** button
  that plays it on that grip as you have it set, saved or not. The converter
  has to be running; DCS does not.
- **A changed haptic profile is felt while you fly.** Save a custom file, in
  SimAppPro or by hand, and the grips play it within half a second instead of
  after the next pause. If the file is broken, what was playing carries on.
- **Stop in Manage Converter.** Stops the converter the proper way: it turns
  off every lamp it lit and every grip motor, then exits, and nothing is
  started again until the next mission. Kill is now offered only after a
  Stop or Restart has failed, because a killed converter leaves the lamps and
  motors as they were.
- **CarrierAce UFC 2 + HUD.** The newer CarrierAce UFC 2 + HUD is recognised
  as the CarrierAce UFC + HUD, with the same lamps, screens and profiles.
- **Reporting a device that is not supported yet.** `dcs-signal
  simapppro-capture` records what SimAppPro sends a WinWing panel while you
  work its lights, into one file to attach to an issue, and
  `dcs-signal controllers` now shows each controller's USB vendor and product
  ids. The new issue forms and `docs/CONTRIBUTING.md` walk through it.
- **Help in the editor.** The **?** in the header opens a Help dialog: the
  profile language guide as before, the Discord for questions, or the forms
  for reporting a bug, asking for a device, or asking for a feature.

### Fixed

- **Lit line along the bottom of the ICP's DED.** The screen's last row of
  pixels was never cleared, so it could stay lit as a thin line under the
  page. It is now cleared with the rest of the screen.
- **Less traffic to the MCDU screen.** Every repaint of an MCDU page sent
  the screen's layout again before the text, about doubling what went to the
  panel. It is now sent only when the layout changes, such as switching
  between aircraft whose CDUs are different widths. Most noticeable on the
  C-130J CNI-MU, whose clock repaints the screen every second.
- **Shutting down or signing out of Windows clears the panels.** Before, a
  converter still running when Windows ended was closed without clearing, so
  lamps stayed lit and a grip motor could keep running on a USB port that
  stays powered with the PC off.
- **Grip motors are always told to stop.** When DCS stops sending (closed,
  crashed or paused), when a mission ends and when the converter exits, every
  grip motor is sent zero even if it was already at zero, so a grip that
  restarted on its own and began vibrating is stopped too.
