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
- **No gear buffet on aircraft with fixed gear, whatever they play.** Eight
  helicopters, the Christen Eagle II and the Edge 540 leave it out even if you
  pick a profile that has it, because gear that is always down would set it off
  all flight.
- **Rotary grip vibration with gear buffet.** Rotary now comes in two, with gear
  buffet and without. The Ka-50 and Mi-24P move from Fixed wing to the one with
  it, unless you chose something else for them.
- **Grip vibration offers the profiles made for the aircraft.** Rotary is no
  longer listed for a fixed wing aircraft, nor Fixed wing for a rotary one. What
  you have chosen already stays, and aircraft you added yourself are offered
  both.
- **Share your grip vibration.** Exporting an aircraft takes along any grip
  vibration profile of your own that it plays, and importing one adds it to
  yours. If you have one of that name already, you are asked for another. **Export...** in the grip vibration editor
  saves one by itself, for someone to bring in with **Import Haptics**.
- **Import a grip vibration profile from SimAppPro.** **Import Haptics**, on the
  profile list while a throttle or stick that can vibrate is plugged in, opens
  where SimAppPro keeps the ones you downloaded. Name it, say whether it is for
  fixed wing or rotary, and it becomes a profile of your own, with the gear
  buffet and turbulence SimAppPro does not have. Any other effect the file
  leaves out is added turned off. Then have every aircraft of that kind play it,
  or choose it for one at a time. This replaces **Custom file**: a file you
  picked before still plays, with a button to import it.
- **Adjust the grip vibration in the editor.** **Edit**, beside **Grip
  vibration**, opens the chosen profile with a card for each effect, such as
  cannon, touchdown and gear buffet. Turn it on or off, set how strong it gets,
  and for effects that grow with speed, the speeds where it starts and where it
  is strongest. Save it as a profile of your own, by name, for this aircraft or
  for every one that ships with the profile you started from, on the throttle,
  the stick or both, and pick it for any other of that kind. Rename one, or
  delete it and pick what the aircraft that used it play instead. The shipped
  profiles are never changed, and one effect or all of them can be reset to
  them.
- **Draw a vibration effect's curve yourself.** **Advanced** on an effect's card
  shows a graph of how strong it is, by speed, time or whatever drives it. Drag
  the points, add or delete them, or type exact numbers. Where an effect has a
  curve for each of several airspeeds, pick which one to change and Try.
- **Try each vibration effect without flying.** Every card has a **Try** button
  that plays it on that grip as you have it set, saved or not. The converter
  has to be running; DCS does not.
- **A changed haptic profile is felt while you fly.** Save a change in the
  editor and the grips play it within half a second instead of after the next
  pause. If the file is broken, what was playing carries on.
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

### Profiles

Every panel's backlight follows the CarrierAce MFD C's, so a change to that
row, `INST_PNL_Backlight`, reaches all of them. A row you have changed yourself
stays as you have it; reset it to get the new one.

#### Backlights at full brightness

Some shipped profiles held the backlights below full. They now go to 255:

- **AH-64D, Mi-24P and FC3:** CarrierAce MFD C backlight, from 175.
- **Christen Eagle II and Yak-52:** CarrierAce MFD C backlight, from 125.
- **A-10C, A-10C2, CH-47Fbl1, F-14, F-14BU, MosquitoFBMkVI and P-51D:** the same
  row changed to 255, but you will see no difference. It follows a
  cockpit knob alone, which already reached full.

#### F-16

- **CarrierAce MFD C backlight:** comes on only once engine RPM passes about
  60%, when the main generator does in the cockpit. The panels are dark until
  then.
- **CarrierAce UFC panel backlight:** dims with the consoles knob like the other
  panels. It followed the MCDU's screen backlight, which is always on.

#### FA-18

- **CarrierAce MFD C backlight:** follows the INST PNL knob instead of the
  CONSOLES knob, and comes on only with the battery switch at ON or ORIDE and
  the BATT SW caution out. The panels are dark until then.
- **PTO2 JETT:** lights only with the Master Arm switch in ARM as well.
- **MCDU and PFP Captain key backlight:** goes dark with the other panels when
  the knob is all the way down. It stayed on at 150.
- **MCDU and PFP Captain screen backlight:** 255, from 150.

#### A-4E-C

- **MCDU Captain key backlight:** goes dark with the other panels when the knob
  is all the way down. It stayed on at 125.

#### F4U-1D

- **CarrierAce MFD C backlight:** follows the left or the right instrument panel
  light knob, whichever moved last, and only with the cockpit lights switch on.
  It followed the left knob alone. Turn either one to change the brightness.

#### FW-190A8

- **CarrierAce MFD C backlight:** follows the lower left UV light instead of the
  instrument lights control, which went dark partway through its turn.

#### A-10C and A-10C2

- **CarrierAce UFC's HUD panel backlight:** goes dark when the knob is all the
  way down. It jumped to full brightness there.
