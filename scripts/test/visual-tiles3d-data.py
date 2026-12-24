"""
The small 3D data of the visual tests (tests/visual/data), each opened by its example's `#small` view so that the
decoding tasks of 3D Tiles and IFC models are drawn on every run:

- `tiles3d-small/`: the root tile of Lille's photomesh (`examples/tiles3d`, a textured b3dm), its children cut off;
- `batiments-3d-small/`: one tile of the IGN's Bâtiments 3D (`examples/batiments-3d`, 3D Tiles 1.1: a glb with
  `EXT_meshopt_compression`, `KHR_mesh_quantization`, `EXT_mesh_features`, `EXT_structural_metadata`), at Clamart;
- `splats-small/`: Gaussian splats made here (`examples/splats`, `KHR_gaussian_splatting` compressed in an SPZ stream
  of version 2, gzipped), a dome and a disc of colours placed in Paris;
- `ifc-small.ifc`: the architecture of buildingSMART's Simple Scene (`examples/ifc`, read by web-ifc), the copy of
  `crates/domain/layers/data/ifc/Building-Architecture.ifc`.

Run: `python3 scripts/test/visual-tiles3d-data.py` (the standard library and curl). The splats are deterministic; the
two downloaded tiles are what their servers answer.
"""

import gzip
import json
import math
import shutil
import struct
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "tests/visual/data"

LILLE = "https://webimaging.lillemetropole.fr/externe/maillage/2020_mel_5cm/"
BATIMENTS = "https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/3dtiles_global-20/1/3dtiles/"
# The smallest of the four tiles of that tileset (40 KB)
BATIMENTS_TILE = "t/1/0/2.glb"

# Where the splats stand: the parvis of Notre-Dame, on the ellipsoid
SPLATS_AT = (2.3488, 48.8530)
SPLATS_COUNT = 4000

# SPZ (Niantic's Gaussian splats, version 2): its magic, a scale of the colours' harmonic, the harmonic's constant
SPZ_MAGIC = 0x5053474E
SPZ_COLOR_SCALE = 0.15
SH_C0 = 0.2820948
# Fractional bits of the 24-bit fixed-point positions: a quarter of a millimetre, up to 2 km
SPZ_FRACTIONAL = 12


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


def east_north_up(lon: float, lat: float) -> list[float]:
    """The column-major matrix from a local east, north, up frame on the ellipsoid (WGS 84) to the Earth's"""
    a, f = 6378137.0, 1 / 298.257223563
    e2 = f * (2 - f)
    lam, phi = math.radians(lon), math.radians(lat)
    n = a / math.sqrt(1 - e2 * math.sin(phi) ** 2)
    origin = [n * math.cos(phi) * math.cos(lam), n * math.cos(phi) * math.sin(lam), n * (1 - e2) * math.sin(phi)]
    east = [-math.sin(lam), math.cos(lam), 0.0]
    north = [-math.sin(phi) * math.cos(lam), -math.sin(phi) * math.sin(lam), math.cos(phi)]
    up = [math.cos(phi) * math.cos(lam), math.cos(phi) * math.sin(lam), math.sin(phi)]

    return [*east, 0, *north, 0, *up, 0, *origin, 1]


def splat_scene() -> list[tuple[tuple[float, float, float], tuple[float, float, float], float]]:
    """Each splat's centre (east, north, up in metres), colour and size: a dome of 15 m over a disc of 30 m"""
    splats = []
    golden = math.pi * (3 - math.sqrt(5))

    for i in range(SPLATS_COUNT):
        t = (i + 0.5) / SPLATS_COUNT
        angle = i * golden
        if i % 2 == 0:
            # The dome: a hemisphere, its colour by its height
            z = t
            r = math.sqrt(1 - z * z)
            centre = (15 * r * math.cos(angle), 15 * r * math.sin(angle), 15 * z)
            colour = (0.9 - 0.6 * z, 0.3 + 0.5 * z, 0.2 + 0.7 * z)
            size = 0.9
        else:
            # The disc: rings of hues around the dome
            r = 30 * math.sqrt(t)
            centre = (r * math.cos(angle), r * math.sin(angle), 0.0)
            hue = (angle / (2 * math.pi)) % 1
            colour = tuple(0.5 + 0.45 * math.cos(2 * math.pi * (hue + k / 3)) for k in range(3))
            size = 0.7
        splats.append((centre, colour, size))

    return splats


def spz(splats: list) -> bytes:
    """The splats as an SPZ stream of version 2, gzipped: positions in glTF's axes (y up), no harmonics"""
    unit = 1 << SPZ_FRACTIONAL
    header = struct.pack("<IIIBBBB", SPZ_MAGIC, 2, len(splats), 0, SPZ_FRACTIONAL, 0, 0)
    fixed = lambda v: struct.pack("<i", round(v * unit))[:3]
    byte = lambda v: max(0, min(255, round(v)))
    positions = b"".join(fixed(e) + fixed(u) + fixed(-n) for (e, n, u), _, _ in splats)
    alphas = bytes(byte(0.9 * 255) for _ in splats)
    colours = bytes(byte(((c - 0.5) / SH_C0 * SPZ_COLOR_SCALE + 0.5) * 255) for _, colour, _ in splats for c in colour)
    scales = bytes(byte((math.log(size) + 10) * 16) for _, _, size in splats for _ in range(3))
    # The identity: x, y and z at zero, w of unit length
    rotations = bytes([128, 128, 128]) * len(splats)

    return gzip.compress(header + positions + alphas + colours + scales + rotations, mtime=0)


def glb(document: dict, binary: bytes) -> bytes:
    """A glTF binary of a document and its buffer, both padded to 4 bytes"""
    text = json.dumps(document, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    binary += b"\0" * (-len(binary) % 4)
    chunks = struct.pack("<II", len(text), 0x4E4F534A) + text + struct.pack("<II", len(binary), 0x004E4942) + binary

    return struct.pack("<III", 0x46546C67, 2, 12 + len(chunks)) + chunks


def splats() -> None:
    """The splats' glb and their tileset, placed by an east, north, up frame"""
    scene = splat_scene()
    stream = spz(scene)
    extensions = ["KHR_gaussian_splatting", "KHR_gaussian_splatting_compression_spz_2"]
    document = {
        "asset": {"version": "2.0"},
        "extensionsUsed": extensions,
        "extensionsRequired": extensions,
        "buffers": [{"byteLength": len(stream)}],
        "bufferViews": [{"buffer": 0, "byteLength": len(stream)}],
        "accessors": [
            {
                "componentType": 5126,
                "count": len(scene),
                "type": "VEC3",
                "min": [-30.5, -0.5, -30.5],
                "max": [30.5, 15.5, 30.5],
            }
        ],
        "meshes": [
            {
                "primitives": [
                    {
                        "mode": 0,
                        "attributes": {"POSITION": 0},
                        "extensions": {
                            "KHR_gaussian_splatting": {
                                "kernel": "ellipse",
                                "extensions": {"KHR_gaussian_splatting_compression_spz_2": {"bufferView": 0}},
                            }
                        },
                    }
                ]
            }
        ],
        "nodes": [{"mesh": 0}],
        "scenes": [{"nodes": [0]}],
        "scene": 0,
    }
    tileset = {
        "asset": {"version": "1.1"},
        "geometricError": 10,
        "root": {
            "transform": east_north_up(*SPLATS_AT),
            "boundingVolume": {"box": [0, 0, 8, 31, 0, 0, 0, 31, 0, 0, 0, 8.5]},
            "geometricError": 0,
            "refine": "REPLACE",
            "content": {"uri": "splats.glb"},
        },
    }
    folder = OUT / "splats-small"

    write_json(folder / "tileset.json", tileset)
    (folder / "splats.glb").write_bytes(glb(document, stream))


def ifc() -> None:
    shutil.copyfile(ROOT / "crates/domain/layers/data/ifc/Building-Architecture.ifc", OUT / "ifc-small.ifc")


if __name__ == "__main__":
    tiles3d()
    batiments()
    splats()
    ifc()
