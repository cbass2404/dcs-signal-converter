# C-130J CNI-MU for DCS Signal Converter

Sends what the C-130J's three CNI-MUs show to DCS Signal Converter, so a
WinCtrl MCDU can show it. DCS-BIOS does not export these screens yet; this
fills the gap in DCS-BIOS's own format, as `PLT_CNI_LINE1` to `14`,
`CPLT_CNI_...` and `AUG_CNI_...`, each with a `_FORMAT` line.

It only reads. Nothing here presses a key or throws a switch. It sends only
to this computer (127.0.0.1, port 16540), and only while you fly the C-130J.

## Installing

DCS Signal Converter's installer puts this folder in
`Saved Games\DCS\Scripts\DSC-Sources\` and either adds this line to
`Saved Games\DCS\Scripts\Export.lua` or shows it for you to add:

```lua
pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Sources\C-130J-CNI\dsc-cni.lua]]); end,nil)
```

Its order relative to the DCS-BIOS line does not matter.

## Removing

Delete that line from `Export.lua`, then delete this folder. Nothing else
refers to it.

## If the screens stay blank

`Saved Games\DCS\Logs\dsc-cni.log` says whether it started, where it found
each CNI-MU, and any error.

## Credits

The page layouts and the logic that places them come from
[WCtrlDcsBiosBridge](https://github.com/landre-cerp/WCtrlDcsBiosBridge)
(MIT), ported to Lua. How it works and why: `docs/SOURCES.md` in DCS Signal
Converter's repository.
