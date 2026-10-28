"""The map an example's Python makes, as the documentation shows it live: its options, layers and calls written to
examples/python/live/<slug>/ (state.json and the page that replays them through the widget's own script, no kernel).

    uv run python scripts/snapshot.py basic [slug…]   (in packages/python; --check: fail if a snapshot is not current)
"""

from __future__ import annotations

import json
import pathlib
import runpy
import sys

ROOT = pathlib.Path(__file__).resolve().parents[3]
LIVE = ROOT / "examples" / "python" / "live"

PAGE = """<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>{title} (Python) · Isard</title>
    <style>
      html, body {{ margin: 0; height: 100%; background: #f2f0eb; }}
    </style>
  </head>
  <body>
    <div id="map"></div>
    <!-- The map the example's Python made (state.json), replayed by the widget's own script as a notebook would -->
    <script type="module" src="../replay.js"></script>
  </body>
</html>
"""


def snapshot(slug: str) -> dict[str, str]:
    """The files of an example's live page: the state its Python leaves, and the page"""
    names = runpy.run_path(str(ROOT / "examples" / "python" / f"{slug}.py"))
    m = names["m"]
    state = {"options": m.options, "layers": m.layers, "height": "100vh", "messages": m._pending}
    title = (names.get("__doc__") or slug).strip().split(":")[0].split(".")[0]
    return {
        "state.json": json.dumps(state, indent=1, ensure_ascii=False) + "\n",
        "index.html": PAGE.format(title=title),
    }


def main(args: list[str]) -> int:
    check = "--check" in args
    stale = []
    for slug in (a for a in args if not a.startswith("--")):
        for name, text in snapshot(slug).items():
            path = LIVE / slug / name
            if check:
                if not path.exists() or path.read_text() != text:
                    stale.append(str(path.relative_to(ROOT)))
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
    if stale:
        print("not current, run scripts/snapshot.py:", *stale, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
