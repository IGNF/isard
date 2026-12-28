# /// script
# requires-python = ">=3.10"
# dependencies = ["rasterio", "numpy"]
# ///
"""
Writes tests/fixtures/cog/two-floats.tif with GDAL (rasterio's): two bands of floats interleaved by pixel, Deflate with
the floating point predictor, whose bytes are summed from one pixel to the next (two bytes apart), not from one byte to
the next as with a band alone. 300 × 200 pixels in tiles of 128, an overview; the first band the column plus 500 times
the row plus 0.25, as the `dem-*` files, the second its opposite over 8. The folder's other files were made with the
same tool by hand. Run: `uv run scripts/test/cog-fixture.py`.
"""

from pathlib import Path

import numpy as np
import rasterio
from rasterio.enums import Resampling
from rasterio.transform import from_origin

OUT = Path(__file__).resolve().parents[2] / "tests/fixtures/cog/two-floats.tif"
WIDTH, HEIGHT, TILE = 300, 200, 128

rows, columns = np.mgrid[0:HEIGHT, 0:WIDTH].astype(np.float32)
band = columns + 500 * rows + 0.25

with rasterio.open(
    OUT,
    "w",
    driver="GTiff",
    width=WIDTH,
    height=HEIGHT,
    count=2,
    dtype="float32",
    crs="EPSG:4326",
    transform=from_origin(6, 46, 0.001, 0.0005),
    tiled=True,
    blockxsize=TILE,
    blockysize=TILE,
    interleave="pixel",
    compress="deflate",
    predictor=3,
) as file:
    file.write(np.stack([band, -band / 8]))
with rasterio.Env(GDAL_TIFF_OVR_BLOCKSIZE=str(TILE)), rasterio.open(OUT, "r+") as file:
    file.build_overviews([2], Resampling.nearest)
print(f"{OUT}: GDAL {rasterio.__gdal_version__}")
