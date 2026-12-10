# C-130J CNI-MU for DCS Signal Converter

Sends what the C-130J's three CNI-MUs show to DCS Signal Converter, so a
WinCtrl MCDU can show it. DCS-BIOS does not export these screens yet; this
fills the gap in DCS-BIOS's own format, as `PLT_CNI_LINE1` to `14`,
`CPLT_CNI_...` and `AUG_CNI_...`, each with a `_FORMAT` line.

It only reads. Nothing here presses a key or throws a switch. It sends only
to this computer (127.0.0.1, port 16540), and only while you fly the C-130J.

## Installing

Tick **C-130J CNI-MU screens** under the optional DCS scripts in DCS Signal
Converter's installer. It puts this folder in `Saved Games\DCS\Scripts\DSC-Sources\`,
then shows this line with a button to copy it. Add it at the end of
`Saved Games\DCS\Scripts\Export.lua`:

```lua
pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Sources\C-130J-CNI\dsc-cni.lua]]); end,nil)
```

The installer never edits `Export.lua`; adding the line is yours. Its order
relative to the DCS-BIOS line does not matter. The screens show from the next
mission you start.

On the MCDU, the C-130J-30 profile puts the pilot's CNI-MU on page key 1, the
copilot's on 2 and the augmented crew's on 3: hold Ctrl and press LSK 1L, 2L
or 3L.

## Removing

Delete that line from `Export.lua`. Then run the installer again and untick
the tool, or uninstall DCS Signal Converter, or delete this folder yourself.
Nothing else refers to it.

## If the screens stay blank

`Saved Games\DCS\Logs\dsc-cni.log` says whether it started, where it found
each CNI-MU, and any error.

## Credits

The page layouts and the logic that places them come from
[WCtrlDcsBiosBridge](https://github.com/landre-cerp/WCtrlDcsBiosBridge)
(MIT), ported to Lua. How it works and why: `docs/SOURCES.md` in DCS Signal
Converter's repository.
