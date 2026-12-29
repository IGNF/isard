"""Writes tests/fixtures/nitf/: small NITF files and what GDAL reads in them (`nitf.json`), the reference of
isard's NITF reader (`isard_graphic_engine::formats::nitf`) and of its images' corners (`isard_layers::xyz::nitf`).

    uv run --with rasterio scripts/test/nitf-fixture.py

GDAL (the one rasterio's wheel carries, its version written in the fixture) writes three of the files, then reads them
all: each image's size, blocks (unless GDAL reads the image row by row), bands and compression, its outer corners (GDAL carries the `IGEOLO` corners, centers of
the corner pixels, half a pixel out) and the colors of a lattice of its pixels. The fifth is the first
rewritten as NITF 2.0, which GDAL reads but does not write. The fourth is the frame of the `nitf` example (vector quantization, `C4`), which isard's own writer made and whose subframes GDAL does not decode: its
pixels (`frame-pixels.json`, not written here) were recorded once from the previous implementation. It checks that the
reader keeps its results, not that it reads the CADRG frames of other tools.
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


def written_as_2_0(name: str, source: str) -> None:
    """The NITF 2.1 file `source` of one image as a NITF 2.0 one, which GDAL reads but does not write: its security
    fields those of MIL-STD-2500A, with a downgrade that depends on an event (`999998`, its description of 40 characters
    after it) in the file's header and in the image's, and a label segment, which 2.1 has not"""
    file = (OUT / source).read_bytes()
    event = b"999998" + b"UNTIL THE EVENT DESCRIBED HERE".ljust(40)
    header, subheader = int(file[354:360]), int(file[363:369])
    label = b"LA" + b" " * 8 + b"LABEL"
    image = file[header:]
    # A classification, then the codes, handling, releases, authority and control number, left blank
    image = image[:123] + b"U" + b" " * 160 + event + image[290:]
    body = (
        b"%06d" % (header + len(event) - 6 + 7)
        + b"001%06d" % (subheader + len(event) - 6)
        + file[369:379]
        + b"000"
        + b"001"
        + b"0010005"
        + file[385:header]
    )
    start = b"NITF02.00" + file[9:119] + b"U" + b" " * 160 + event + file[286:342]

    (OUT / name).write_bytes(start + b"%012d" % (len(start) + 12 + len(body) + len(image) + len(label)) + body + image + label)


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
    written_as_2_0("older.ntf", "rgb.ntf")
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
            case("older.ntf", 7, 0),
        ],
    }
    (OUT / "nitf.json").write_text(json.dumps(fixture, separators=(",", ":")) + "\n")
    print(f"{OUT}: {len(fixture['cases'])} cases")
