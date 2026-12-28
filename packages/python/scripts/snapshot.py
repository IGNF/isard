"""The map an example's Python makes, as the documentation shows it live: its options, layers and calls written to
examples/python/live/<slug>/ (state.json and the page that replays them through the widget's own script, no kernel).

    uv run python scripts/snapshot.py basic [slug…]   (in packages/python; --check: fail if a snapshot is not current)
    uv run python scripts/snapshot.py --out DIR [slug…]   (each state alone, every example without a slug)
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
    state = {"options": m.options, "layers": m.layers, "height": "100vh", "messages": m._replay.messages(animated=True)}
    title = (names.get("__doc__") or slug).strip().split(":")[0].split(".")[0]
    return {
        "state.json": json.dumps(state, indent=1, ensure_ascii=False) + "\n",
        "index.html": PAGE.format(title=title),
    }


def answer_from(fixtures: pathlib.Path) -> None:
    """The WFS requests of the examples answered from recorded fixtures (`<sha256 of the URL, 20>.gz`), as the visual
    tests answer the TypeScript versions"""
    import gzip
    import hashlib

    from isard_map import _geoplateforme

    def fetch_json(url: str) -> object:
        key = hashlib.sha256(url.encode()).hexdigest()[:20]
        body = fixtures / f"{key}.gz"
        if not body.exists():
            raise LookupError(f"no fixture for {url[:120]}")
        return json.loads(gzip.decompress(body.read_bytes()))

    _geoplateforme.fetch_json = fetch_json


def main(args: list[str]) -> int:
    check = "--check" in args
    # --fixtures DIR: the Géoplateforme answered from the visual tests' recorded fixtures (their manifest, by URL)
    if "--fixtures" in args:
        answer_from(pathlib.Path(args[args.index("--fixtures") + 1]).resolve())
        args = [a for i, a in enumerate(args) if a != "--fixtures" and args[i - 1] != "--fixtures"]
    # --out DIR: each example's state alone, DIR/<slug>.json (the visual tests' Python versions), failures reported
    if "--out" in args:
        out = pathlib.Path(args[args.index("--out") + 1]).resolve()
        out.mkdir(parents=True, exist_ok=True)
        slugs = [a for a in args if not a.startswith("--") and a != args[args.index("--out") + 1]]
        failed = []
        for slug in slugs or sorted(p.stem for p in (ROOT / "examples" / "python").glob("*.py")):
            try:
                (out / f"{slug}.json").write_text(snapshot(slug)["state.json"])
            except Exception as error:  # noqa: BLE001 (an example's data unreachable: the others still made)
                print(f"{slug}: {error}")
                failed.append(slug)
        return 1 if failed else 0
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
