"""Check the C-130J CNI tool's Lua against WCtrlDcsBiosBridge's own output.

tools/c130j-cni-test/fixtures holds pages captured from a running C-130J,
copied from the bridge (MIT). tools/c130j-cni-test/expected holds what the
bridge's C# makes of each one: the page it resolves to and every cell's
character, size and highlight, generated once with the bridge's code at the
commit render.lua was ported from. This runs render.lua over the same
captures under DCS's own Lua interpreter and reports every cell that differs.

Needs DCS installed (for bin/luae.exe), so it is a local check and not part
of CI. Then runs tools/c130j-cni-test/scenarios.lua, the checks that need more than
one page: radio power, the INAV corner and the session map. Last,
tools/c130j-cni-test/export.lua runs dsc-cni.lua itself against a stand-in
sim and this decodes what it sent, as the converter would.

Run it after any change to the tool's Lua:

    python tools/c130j_cni_test.py ["D:/Eagle Dynamics/DCS World"]

Without an argument the DCS folder comes from the registry, as the installer
finds it.
"""

import json
import subprocess
import sys
import tempfile
import winreg
from pathlib import Path

ROOT = Path(__file__).parent
TOOL = ROOT / "sources" / "C-130J-CNI"
TESTS = ROOT / "c130j-cni-test"

# The bridge maps three of the module's characters to glyphs before it
# draws; the tool sends them as the module wrote them, so the expected
# output is mapped back before comparing.
UNMAP = {"\u00b0": "^", "\u2610": "]"}


def dcs_folder() -> Path:
    if len(sys.argv) > 1:
        return Path(sys.argv[1])
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Eagle Dynamics\DCS World") as key:
        return Path(winreg.QueryValueEx(key, "Path")[0])


def lua(value) -> str:
    """A Python value as a Lua constructor. Strings go out as UTF-8 bytes in
    decimal escapes where not plain ASCII, so the file is ASCII."""
    if value is None:
        return "nil"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return repr(value)
    if isinstance(value, str):
        out = []
        for b in value.encode("utf-8"):
            c = chr(b)
            out.append("\\" + c if c in '"\\' else c if 32 <= b < 127 else "\\%d" % b)
        return '"' + "".join(out) + '"'
    if isinstance(value, list):
        return "{" + ",".join(lua(v) for v in value) + "}"
    if isinstance(value, dict):
        return "{" + ",".join(f"[{lua(k)}]={lua(v)}" for k, v in value.items()) + "}"
    raise TypeError(type(value))


RUNNER = r"""
local tool, data = ...
local render = loadfile(tool .. "render.lua")(tool)
local schema = render.load_schema(tool .. "pages.lua")
local resolve = render.resolver(schema)
for _, case in ipairs(dofile(data)) do
    local cni = case.cni
    local blocks = render.flatten(cni.blocks)
    local page = resolve(cni.title, blocks)
    io.write("PAGE\t", case.name, "\t", page and page.name or "", "\n")
    local lines, styles = render.render(page, blocks, cni.radios, cni.soln, nil)
    for i = 1, #lines do
        io.write("LINE\t", case.name, "\t", i, "\t", lines[i], "\t", styles[i], "\n")
    end
end
"""


# One page for each unit, pilot first.
EXPORT_PAGES = ["232316-006", "legs-1", "dump-013"]
UNITS = ["PLT", "CPLT", "AUG"]
BASE, LINE_BYTES, COLUMNS, LINES = 0xF000, 26, 25, 14


def decode(frame: bytes) -> dict[int, bytes]:
    """Each write in a frame, by address, as the converter's decoder reads
    it. Asserts on a frame it would not read the same way."""
    assert frame[:4] == b"UUUU", "frame does not start with the sync"
    assert b"UUUU" not in frame[4:], "data would resync the decoder"
    out, i = {}, 4
    while i < len(frame):
        address = int.from_bytes(frame[i : i + 2], "little")
        count = int.from_bytes(frame[i + 2 : i + 4], "little")
        assert count % 2 == 0, "odd count"
        out[address] = frame[i + 4 : i + 4 + count]
        i += 4 + count
    assert i == len(frame), "frame ends inside a write"
    return out


def format_line(text: str, style: str, size: str) -> str:
    return "".join(
        "i" if st == "i" else "b" if ch != " " and sz != "s" else " "
        for ch, st, sz in zip(text, style, size)
    )


def check_export(stdout: str) -> int:
    """Decodes what dsc-cni.lua sent and checks each phase of the mission."""
    want: dict[tuple[int, int], tuple[str, str]] = {}
    phases: dict[str, list[dict[int, bytes]]] = {}
    for row in stdout.splitlines():
        parts = row.split("\t")
        if parts[0] == "REF":
            unit, line = int(parts[1]), int(parts[2])
            want[(unit, line)] = (parts[3], format_line(parts[3], parts[4], parts[5]))
        else:
            phases.setdefault(parts[0], []).append(decode(bytes.fromhex(parts[1])))

    def screen(frames: list[dict[int, bytes]]) -> dict[tuple[int, int], tuple[str, str]]:
        image: dict[int, bytes] = {}
        for f in frames:
            image.update(f)
        out = {}
        for unit in range(1, 4):
            for line in range(1, LINES + 1):
                at = BASE + ((unit - 1) * LINES + line - 1) * 2 * LINE_BYTES
                data = image.get(at)
                if data is not None:
                    assert len(data) == 2 * LINE_BYTES, f"write at {at:#x} is {len(data)} bytes"
                    out[(unit, line)] = (
                        data[:COLUMNS].decode("latin-1"),
                        data[LINE_BYTES : LINE_BYTES + COLUMNS].decode("latin-1"),
                    )
        return out

    wrong = 0

    def expect(ok: bool, what: str) -> None:
        nonlocal wrong
        if not ok:
            print("export:", what)
            wrong += 1

    shown = screen(phases.get("RUN", []))
    for key, line in want.items():
        got = shown.get(key)
        if got != line:
            unit, n = key
            print(f"export: {UNITS[unit - 1]}_CNI_LINE{n}")
            print(f"  got      |{got[0] if got else ''}|  |{got[1] if got else ''}|")
            print(f"  expected |{line[0]}|  |{line[1]}|")
            wrong += 1
    expect(len(want) == 3 * LINES, "a unit has no reference page")
    expect(not phases.get("QUIET"), "sent something with nothing changed")
    expect(screen(phases.get("RESEND", [])) == shown, "the resend is not the whole screen")
    blank = (" " * COLUMNS, " " * COLUMNS)
    stopped = screen(phases.get("STOP", []))
    expect(
        len(stopped) == 3 * LINES and all(v == blank for v in stopped.values()),
        "stopping does not blank every line",
    )
    print(f"export: {len(want)} lines over {len(UNITS)} units, {wrong} differences")
    return wrong + check_catalogue()


def check_catalogue() -> int:
    """The signal list says what the Lua sends: the file is what the
    generator writes, and every address is where the decode above found it."""
    import c130j_cni_catalogue as gen

    wrong = 0
    on_disk = json.loads(gen.OUT.read_text(encoding="ascii"))
    if on_disk != gen.catalogue():
        print("catalogue: doc/json/C-130J.json is stale; run tools/c130j_cni_catalogue.py")
        wrong += 1
    count = 0
    for controls in on_disk.values():
        for name, control in controls.items():
            count += 1
            unit = UNITS.index(name.split("_")[0]) + 1
            line = int(name.split("LINE")[1].split("_")[0])
            at = BASE + ((unit - 1) * LINES + line - 1) * 2 * LINE_BYTES
            if name.endswith("_FORMAT"):
                at += LINE_BYTES
            out = control["outputs"][0]
            if out["address"] != at or out["max_length"] != COLUMNS:
                print(f"catalogue: {name} at {out['address']:#x}, sent at {at:#x}")
                wrong += 1
    if count != 2 * LINES * len(UNITS):
        print(f"catalogue: {count} signals, expected {2 * LINES * len(UNITS)}")
        wrong += 1
    print(f"catalogue: {count} signals, {wrong} differences")
    return wrong


def main() -> int:
    luae = dcs_folder() / "bin" / "luae.exe"
    cases = []
    expected = {}
    for path in sorted((TESTS / "fixtures").glob("*.json")):
        name = path.stem
        cases.append({"name": name, "cni": json.loads(path.read_text(encoding="utf-8"))["cni"]})
        expected[name] = json.loads((TESTS / "expected" / path.name).read_text(encoding="utf-8"))

    with tempfile.TemporaryDirectory() as tmp:
        data = Path(tmp) / "cases.lua"
        data.write_text("return " + lua(cases) + "\n", encoding="ascii")
        runner = Path(tmp) / "runner.lua"
        runner.write_text(RUNNER, encoding="ascii")
        run = subprocess.run(
            [str(luae), str(runner), str(TOOL) + "\\", str(data)],
            capture_output=True,
        )
        # The multi-page checks, over the same captures by name.
        by_name = Path(tmp) / "fixtures.lua"
        by_name.write_text(
            "return " + lua({c["name"]: {"cni": c["cni"]} for c in cases}) + "\n", encoding="ascii"
        )
        scenarios = subprocess.run(
            [str(luae), str(TESTS / "scenarios.lua"), str(TOOL) + "\\", str(by_name)],
            capture_output=True,
        )
        export = subprocess.run(
            [str(luae), str(TESTS / "export.lua"), str(TOOL) + "\\", str(by_name), *EXPORT_PAGES],
            capture_output=True,
        )
    for done in (run, scenarios, export):
        if done.returncode != 0:
            print(done.stderr.decode("latin-1"))
            return 1

    got_pages, got_lines = {}, {}
    for row in run.stdout.decode("latin-1").splitlines():
        parts = row.split("\t")
        if parts[0] == "PAGE":
            got_pages[parts[1]] = parts[2] or None
        elif parts[0] == "LINE":
            got_lines[(parts[1], int(parts[2]))] = (parts[3], parts[4])

    wrong = 0
    for name, want in expected.items():
        if got_pages.get(name) != want["page"]:
            print(f"{name}: page {got_pages.get(name)!r}, expected {want['page']!r}")
            wrong += 1
            continue
        for i, line in enumerate(want["lines"], start=1):
            text = "".join(UNMAP.get(c, c) for c in line["text"])
            got = got_lines.get((name, i))
            if got != (text, line["style"]):
                print(f"{name} line {i}:")
                print(f"  got      |{got[0] if got else ''}|  {got[1] if got else ''}")
                print(f"  expected |{text}|  {line['style']}")
                wrong += 1
    print(f"{len(expected)} pages, {wrong} differences")

    failed = 0
    for row in scenarios.stdout.decode("latin-1").splitlines():
        parts = row.split("\t")
        if parts[0] == "FAIL":
            print("scenario failed:", parts[1])
        elif parts[0] == "SCENARIOS":
            failed = int(parts[2])
            print(f"{parts[1]} scenario checks, {failed} failed")

    export_wrong = check_export(export.stdout.decode("latin-1"))
    return 1 if wrong or failed or export_wrong else 0


if __name__ == "__main__":
    sys.exit(main())
