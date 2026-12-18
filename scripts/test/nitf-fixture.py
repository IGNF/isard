"""Writes tests/fixtures/nitf/: small NITF 2.1 files and what GDAL reads in them (`nitf.json`), the reference of
isard's NITF reader (`isard_graphic_engine::formats::nitf`) and of its images' corners (`isard_layers::xyz::nitf`).

    uv run --with rasterio scripts/test/nitf-fixture.py

GDAL (the one rasterio's wheel carries, its version written in the fixture) writes three of the files, then reads them
all: each image's size, blocks (unless GDAL reads the image row by row), bands and compression, its outer corners (GDAL carries the `IGEOLO` corners, centers of
the corner pixels, half a pixel out) and the colors of a lattice of its pixels. The fourth file is the CADRG-like
frame of the `nitf` example (vector quantization), which GDAL does not write, and whose subframes it does not decode
(isard's own writer made it): its pixels are those the former TypeScript reader gave (`frame-pixels.json`, recorded
once, not written here).
"""

import json
import subprocess
from pathlib import Path

import numpy
import rasterio
from rasterio.io import MemoryFile
from rasterio.shutil import copy
from rasterio.transform import from_bounds

OUT = Path(__file__).parents[2] / "tests/fixtures/nitf"
FRAME = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v11/nitf/briancon-plan.ntf"
# Over Briançon: bounds on whole arc-seconds, as `IGEOLO` writes them
WEST, SOUTH, EAST, NORTH = 6.6, 44.88, 6.68, 44.92


def picture(width: int, height: int) -> numpy.ndarray:
    """Three bands of smooth gradients, each its own: a color tells where its pixel was"""
    x, y = numpy.meshgrid(numpy.arange(width), numpy.arange(height))

    return numpy.stack([x * 255 // (width - 1), y * 255 // (height - 1), (x + y) * 255 // (width + height - 2)]).astype(
        numpy.uint8
    )


def written(name: str, bands: numpy.ndarray, colormap: dict | None = None, **options: object) -> None:
    """`bands` as a NITF file of GDAL, copied from a GeoTIFF in memory (JPEG blocks are only written by a copy)"""
    count, height, width = bands.shape
    profile = {
        "driver": "GTiff",
        "width": width,
        "height": height,
        "count": count,
        "dtype": "uint8",
        "crs": "EPSG:4326",
        "transform": from_bounds(WEST, SOUTH, EAST, NORTH, width, height),
    }

    with MemoryFile() as memory:
        with memory.open(**profile) as source:
            source.write(bands)
            if colormap:
                source.write_colormap(1, colormap)
        with memory.open() as source:
            copy(source, OUT / name, driver="NITF", ICORDS="G", **options)


def case(name: str, step: int, tolerance: int) -> dict:
    """What GDAL reads in a file: its first image's description, its corners and one pixel in `step` each way as RGB
    (`step` 0: neither, GDAL does not read the sections of the example's frame, which hold both)"""
    with rasterio.open(OUT / name) as image:
        tags = image.tags()
        bands = image.read() if step else numpy.zeros((3, 0, 0))
        if step and image.count == 1 and image.colorinterp[0].name == "palette":
            colors = image.colormap(1)
            table = numpy.array([colors.get(value, (0, 0, 0))[:3] for value in range(256)])
            bands = numpy.moveaxis(table[bands[0]], 2, 0)
        elif step and image.count == 1:
            bands = numpy.stack([bands[0]] * 3)
        corners = [image.transform * at for at in [(0, 0), (image.width, 0), (image.width, image.height), (0, image.height)]]
        block_height, block_width = image.block_shapes[0]

        return {
            "file": name,
            "columns": image.width,
            "rows": image.height,
            "block": [block_width, block_height] if block_height > 1 else None,
            "bands": image.count,
            "compression": tags["NITF_IC"],
            "corners": [list(corner) for corner in corners] if step else None,
            "tolerance": tolerance,
            "pixels": [
                [x, y, *(int(bands[b, y, x]) for b in range(3))]
                for y in range(0, image.height if step else 0, step or 1)
                for x in range(0, image.width, step or 1)
            ],
        }


# No side files (`.aux.xml`): the reference is what the NITF files themselves say
with rasterio.Env(GDAL_PAM_ENABLED="NO"):
    OUT.mkdir(parents=True, exist_ok=True)
    rgb = picture(96, 64)
    written("rgb.ntf", rgb, IC="NC", BLOCKXSIZE=32, BLOCKYSIZE=32)
    written("jpeg.ntf", picture(128, 64), IC="C3", BLOCKXSIZE=64, BLOCKYSIZE=64, QUALITY=90)
    written("palette.ntf", rgb[2:3] // 16, colormap={v: (v * 17, 255 - v * 17, v * 5, 255) for v in range(16)}, IC="NC")
    subprocess.run(["curl", "--silent", "--fail", "--output", OUT / "frame.ntf", FRAME], check=True)  # noqa: S603, S607

    fixture = {
        "reference": f"GDAL {rasterio.__gdal_version__} (rasterio {rasterio.__version__}), scripts/test/nitf-fixture.py",
        "cornerTolerance": 1e-9,
        "cases": [
            case("rgb.ntf", 7, 0),
            # Two JPEG decoders round a color differently
            case("jpeg.ntf", 9, 6),
            case("palette.ntf", 7, 0),
            case("frame.ntf", 0, 0),
        ],
    }
    (OUT / "nitf.json").write_text(json.dumps(fixture, separators=(",", ":")) + "\n")
    print(f"{OUT}: {len(fixture['cases'])} cases")
