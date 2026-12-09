"""Write the C-130J CNI tool's signal list, shaped like a DCS-BIOS module file.

The tool sends each CNI-MU's 14 lines and their formats as DCS-BIOS strings
(see tools/sources/C-130J-CNI/dsc-cni.lua). This writes the matching entries
to tools/sources/C-130J-CNI/doc/json/C-130J.json, in DCS-BIOS's own shape and
under the same categories DCS-BIOS gives each unit's keys and lamps, so the
converter's catalogue builder folds them into the C-130J module as if
DCS-BIOS had them, and the day DCS-BIOS does, its own entries take over.

Run it after changing the layout in dsc-cni.lua; tools/c130j_cni_test.py
checks the two agree:

    python tools/c130j_cni_catalogue.py
"""

import json
from pathlib import Path

OUT = Path(__file__).parent / "sources" / "C-130J-CNI" / "doc" / "json" / "C-130J.json"

# As dsc-cni.lua lays them out: from BASE, each unit's lines in order, each
# line followed by its format, every string starting on a word.
BASE = 0xF000
LINE_BYTES = 26
COLUMNS = 25
LINES = 14
UNITS = ["PLT", "CPLT", "AUG"]
CATEGORY = "{} Communication/Navigation/Identification Management Unit"
UNIT_NAMES = {"PLT": "Pilot", "CPLT": "Copilot", "AUG": "Aug Crew"}


def address(unit: int, line: int, fmt: bool) -> int:
    return BASE + ((unit * LINES + line - 1) * 2 + (1 if fmt else 0)) * LINE_BYTES


def entry(category: str, identifier: str, description: str, at: int) -> dict:
    return {
        "category": category,
        "control_type": "display",
        "description": description,
        "identifier": identifier,
        "inputs": [],
        "outputs": [
            {
                "address": at,
                "address_identifier": f"C_130J_{identifier}_A",
                "description": description,
                "max_length": COLUMNS,
                "suffix": "",
                "type": "string",
            }
        ],
    }


def catalogue() -> dict:
    out: dict = {}
    for u, prefix in enumerate(UNITS):
        category = CATEGORY.format(prefix)
        controls = out.setdefault(category, {})
        who = UNIT_NAMES[prefix]
        for line in range(1, LINES + 1):
            name = f"{prefix}_CNI_LINE{line}"
            controls[name] = entry(category, name, f"{who} CNI-MU Line {line}", address(u, line, False))
            controls[name + "_FORMAT"] = entry(
                category,
                name + "_FORMAT",
                f"{who} CNI-MU Line {line} Format (i=inverse, b=big)",
                address(u, line, True),
            )
    return out


def main() -> None:
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(catalogue(), indent=2) + "\n", encoding="ascii", newline="\r\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
