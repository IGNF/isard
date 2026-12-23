"""
The small 3D data of the visual tests (tests/visual/data), each opened by its example's `#small` view so that the
decoding tasks of 3D Tiles and IFC models are drawn on every run:

- `tiles3d-small/`: the root tile of Lille's photomesh (`examples/tiles3d`, a textured b3dm), its children cut off;
- `batiments-3d-small/`: one tile of the IGN's Bâtiments 3D (`examples/batiments-3d`, 3D Tiles 1.1: a glb with
  `EXT_meshopt_compression`, `KHR_mesh_quantization`, `EXT_mesh_features`, `EXT_structural_metadata`), at Clamart;
- `ifc-small.ifc`: the architecture of buildingSMART's Simple Scene (`examples/ifc`, read by web-ifc), the copy of
  `crates/domain/layers/data/ifc/Building-Architecture.ifc`.

Run: `python3 scripts/test/visual-tiles3d-data.py` (the standard library and curl): the two downloaded tiles are what
their servers answer.
"""

import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "tests/visual/data"

LILLE = "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/"
BATIMENTS = "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/3dtiles_global-20/1/3dtiles/"
# The smallest of the four tiles of that tileset (40 KB)
BATIMENTS_TILE = "t/1/0/2.glb"

def download(url: str) -> bytes:
    """A URL's bytes, by curl (the system's certificates)"""
    return subprocess.run(["curl", "-sf", url], capture_output=True, check=True).stdout


def write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n")


def tiles3d() -> None:
    """Lille's tileset with its root only"""
    tileset = json.loads(download(LILLE + "tileset.json"))
    root = {k: v for k, v in tileset["root"].items() if k != "children"}
    folder = OUT / "tiles3d-small"

    write_json(folder / "tileset.json", {**tileset, "root": root})
    (folder / root["content"]["uri"]).write_bytes(download(LILLE + root["content"]["uri"]))


def batiments() -> None:
    """One tile of Bâtiments 3D as the root of its own tileset"""
    tileset = json.loads(download(BATIMENTS + "tileset.json"))
    tile = next(c for c in tileset["root"]["children"] if c["content"]["uri"] == BATIMENTS_TILE)
    folder = OUT / "batiments-3d-small"

    write_json(folder / "tileset.json", {**tileset, "root": {**tile, "content": {"uri": "tile.glb"}}})
    (folder / "tile.glb").write_bytes(download(BATIMENTS + BATIMENTS_TILE))


def ifc() -> None:
    shutil.copyfile(ROOT / "crates/domain/layers/data/ifc/Building-Architecture.ifc", OUT / "ifc-small.ifc")


if __name__ == "__main__":
    tiles3d()
    batiments()
    ifc()
