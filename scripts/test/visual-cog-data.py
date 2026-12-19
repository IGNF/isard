# /// script
# requires-python = ">=3.10"
# dependencies = ["rasterio", "numpy"]
# ///
"""
The two small COGs of the visual test `cog-small` (tests/visual/data): a synthetic DEM in longitudes and latitudes
(floats, deflate with predictor, 128-pixel tiles, overviews) and an image of it in UTM 31N (hillshade colored by
altitude, JPEG, 128-pixel tiles, overviews), so that both the relief and the draped image go through the Rust COG
reader and the engine's reprojection. Run: `uv run scripts/test/visual-cog-data.py`. The files are deterministic.
"""

from pathlib import Path

import numpy as np
import rasterio
from rasterio.crs import CRS
from rasterio.transform import from_bounds
from rasterio.warp import Resampling, calculate_default_transform, reproject, transform_bounds

OUT = Path(__file__).resolve().parents[2] / "tests/visual/data"
WEST, SOUTH, EAST, NORTH = 6.78, 45.75, 6.98, 45.95
DEM_SIZE = 256
RGB_RESOLUTION = 36  # m

# Altitude (m) and its color, from the valleys to the snow
RAMP = [
    (500, (47, 107, 58)),
    (1200, (159, 184, 107)),
    (2000, (217, 197, 139)),
    (2800, (165, 130, 106)),
    (3400, (242, 242, 242)),
    (4000, (255, 255, 255)),
]


def altitudes() -> np.ndarray:
    """A ridged relief from a few sines: a valley across, peaks to the south-east"""
    y, x = np.mgrid[0:DEM_SIZE, 0:DEM_SIZE] / DEM_SIZE
    z = np.zeros((DEM_SIZE, DEM_SIZE))
    for k, (fx, fy, phase) in enumerate([(2, 3, 0.3), (5, 4, 1.1), (9, 7, 2.0), (17, 13, 0.7), (31, 29, 1.9)]):
        z += np.abs(np.sin(2 * np.pi * (fx * x + fy * y) + phase)) / (1 + 1.4 * k)
    ridge = 1 - np.abs(np.sin(np.pi * (x * 1.2 + y * 0.6) + 0.4))
    height = 500 + 1900 * z / z.max() + 1500 * ridge**3 * (0.3 + 0.7 * (x + (1 - y)) / 2)

    return height.round(1).astype("float32")


def colored(height: np.ndarray, resolution: tuple[float, float]) -> np.ndarray:
    """The altitude colored and shaded from the north-west"""
    dy, dx = np.gradient(height, resolution[1], resolution[0])
    azimuth, elevation = np.radians(315), np.radians(40)
    slope = np.arctan(np.hypot(dx, dy))
    aspect = np.arctan2(dy, -dx)
    shade = np.sin(elevation) * np.cos(slope) + np.cos(elevation) * np.sin(slope) * np.cos(azimuth - aspect)
    shade = np.clip(shade, 0, 1)
    stops = np.array([a for a, _ in RAMP])
    bands = [np.interp(height, stops, [c[i] for _, c in RAMP]) * (0.35 + 0.65 * shade) for i in range(3)]

    return np.clip(np.stack(bands), 0, 255).astype("uint8")


def write_cog(path: Path, data: np.ndarray, crs: CRS, transform, **options) -> None:
    """The array as a COG, through a GeoTIFF in memory (the COG driver copies)"""
    with rasterio.MemoryFile() as mem:
        with mem.open(driver="GTiff", count=data.shape[0], height=data.shape[1], width=data.shape[2],
                      dtype=data.dtype, crs=crs, transform=transform) as src:
            src.write(data)
        with mem.open() as src:
            profile = {**src.profile, "driver": "COG", **options}
            for key in ("tiled", "blockxsize", "blockysize", "interleave"):
                profile.pop(key, None)
            with rasterio.open(path, "w", **profile) as dst:
                dst.write(src.read())


def main() -> None:
    wgs84, utm = CRS.from_epsg(4326), CRS.from_epsg(32631)
    height = altitudes()
    dem_transform = from_bounds(WEST, SOUTH, EAST, NORTH, DEM_SIZE, DEM_SIZE)
    write_cog(OUT / "cog-small-dem.tif", height[np.newaxis], wgs84, dem_transform,
              compress="DEFLATE", predictor=3, blocksize=128, overview_resampling="average")

    bounds = transform_bounds(wgs84, utm, WEST, SOUTH, EAST, NORTH)
    transform, width, rows = calculate_default_transform(wgs84, utm, DEM_SIZE, DEM_SIZE, WEST, SOUTH, EAST, NORTH,
                                                         resolution=RGB_RESOLUTION)
    warped = np.full((rows, width), np.nan, dtype="float32")
    reproject(height, warped, src_transform=dem_transform, src_crs=wgs84, dst_transform=transform, dst_crs=utm,
              resampling=Resampling.bilinear, dst_nodata=np.nan)
    warped = np.where(np.isnan(warped), np.nanmin(warped), warped)
    rgb = colored(warped, (transform.a, -transform.e))
    write_cog(OUT / "cog-small-rgb.tif", rgb, utm, transform,
              compress="JPEG", quality=85, blocksize=128, overview_resampling="average")
    print(bounds)


main()
