"""Check the haptics Export.lua script against a stand-in sim.

tools/haptics-test/export.lua runs tools/haptics/dsc-haptics.lua as DCS would,
with DCS's export functions and socket stood in for, and checks every line it
sends: the rate, the fields, what is left out, and when nothing is sent.

Needs DCS installed (for bin/luae.exe, DCS's own Lua), so it is a local check
and not part of CI. Run it after any change to the script:

    python tools/haptics_test.py ["D:/Eagle Dynamics/DCS World"]

Without an argument the DCS folder comes from the registry, as the installer
finds it.
"""

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from c130j_cni_test import dcs_folder

ROOT = Path(__file__).parent
TOOL = ROOT / "haptics"
TESTS = ROOT / "haptics-test"


def main() -> int:
    luae = dcs_folder() / "bin" / "luae.exe"
    with tempfile.TemporaryDirectory() as saved_games:
        (Path(saved_games) / "Logs").mkdir()
        # A copy, so the test can turn debug mode on beside it.
        tool = Path(saved_games) / "DSC-Haptics"
        shutil.copytree(TOOL, tool)
        done = subprocess.run(
            [str(luae), str(TESTS / "export.lua"), str(tool) + "\\", saved_games + "\\"],
            capture_output=True,
        )
    out = done.stdout.decode("latin-1").strip()
    if done.returncode != 0 or not out.startswith("ok"):
        print(out)
        print(done.stderr.decode("latin-1"))
        return 1
    print(f"haptics export: {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
