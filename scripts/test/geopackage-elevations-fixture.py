# /// script
# requires-python = ">=3.10"
# dependencies = ["rasterio==1.5.2", "numpy"]
# ///
"""Writes the contract fixture of a GeoPackage's elevations (the tiled gridded coverage extension, OGC 17-066r1).
Never edited by hand: run this again when a file or a case changes.

    uv run --no-project scripts/test/geopackage-elevations-fixture.py
    bunx biome check --write tests/fixtures/geopackage-elevations.json

GDAL writes the files (`tests/fixtures/archives/elevations-*.gpkg`) and reads them back:

- `elevations-integer.gpkg`: PNGs of 16 bits, each tile with its own scale and offset, a no-data value,
  in Lambert-93, two levels
- `elevations-float.gpkg`: metres in TIFFs of 32-bit floats, a no-data value, in longitudes and latitudes

`tests/fixtures/geopackage-elevations.json`: each tile's altitudes as GDAL gives them (null: no data), by level, column
and row, one pixel in `STEP`. Read by `crates/domain/layers/tests/archives.rs`.
"""

import json
import sqlite3
from pathlib import Path

import numpy as np
import rasterio
import rasterio.shutil
from rasterio.enums import Resampling
from rasterio.transform import from_origin

FIXTURES = Path(__file__).resolve().parents[2] / "tests" / "fixtures"
TILE = 64
STEP = 7
NO_DATA = -9999.0


def slopes(width: int, height: int) -> np.ndarray:
    """Altitudes from below the sea to a mountain's, tenths of a metre, with a hole without data"""
    rows, columns = np.mgrid[0:height, 0:width]
    altitudes = np.round(-20 + columns * 13.7 + rows * 2.3, 1).astype("float32")
    altitudes[10:20, 30:45] = NO_DATA

    return altitudes


def write(name: str, crs: str, transform, tile_format: str, levels: list[int]) -> Path:
    path = FIXTURES / "archives" / name
    path.unlink(missing_ok=True)
    altitudes = slopes(2 * TILE, 2 * TILE)
    size = 2 * TILE

    # Copied from a GeoTIFF: a GeoPackage created empty does not keep the no-data value
    with rasterio.MemoryFile() as memory:
        with memory.open(
            driver="GTiff", dtype="float32", count=1, width=size, height=size, crs=crs, transform=transform, nodata=NO_DATA
        ) as file:
            file.write(altitudes, 1)
        with memory.open() as file:
            # GDAL rounds what it reads to the precision the file gives (a metre by default)
            rasterio.shutil.copy(
                file, path, driver="GPKG", TILE_FORMAT=tile_format, BLOCKSIZE=TILE, PRECISION=0.0001
            )
    if levels:
        with rasterio.open(path, "r+") as file:
            file.build_overviews(levels, Resampling.nearest)

    return path


def read(path: Path) -> dict:
    """Its tiles as GDAL gives them"""
    tiles = []

    with sqlite3.connect(path) as database:
        table = database.execute("SELECT table_name FROM gpkg_contents").fetchone()[0]
        # The levels that have tiles, the finest first
        zooms = [z for (z,) in database.execute(f'SELECT DISTINCT zoom_level FROM "{table}" ORDER BY zoom_level DESC')]

    for factor, zoom in enumerate(zooms):
        options = {} if factor == 0 else {"overview_level": factor - 1}

        with rasterio.open(path, **options) as file:
            band = file.read(1)
            for row in range(file.height // TILE):
                for column in range(file.width // TILE):
                    tile = band[row * TILE : (row + 1) * TILE, column * TILE : (column + 1) * TILE]
                    values = [None if v == file.nodata else round(float(v), 4) for v in tile[::STEP, ::STEP].flat]
                    tiles.append({"tile": [zoom, column, row], "altitudes": values})

    with rasterio.open(path) as file:
        return {
            "file": path.name,
            "table": table,
            "epsg": file.crs.to_epsg(),
            "extent": list(file.bounds),
            "resolution": list(file.res),
            "tiles": tiles,
        }


files = [
    write("elevations-integer.gpkg", "EPSG:2154", from_origin(900000, 6500000, 25, 25), "PNG", [2]),
    write("elevations-float.gpkg", "EPSG:4326", from_origin(6, 45.5, 0.001, 0.001), "TIFF", []),
]
fixture = {"tile": TILE, "step": STEP, "files": [read(path) for path in files]}
(FIXTURES / "geopackage-elevations.json").write_text(json.dumps(fixture, separators=(",", ":")) + "\n")
