"""Cloud-Optimized GeoTIFF: the Mont Blanc from two COGs read by range requests, no tile server. An image of
Sentinel-2 in true colors (UTM 31N, 10 m, 330 MB: its overviews chosen by the view, its tiles decoded in the workers,
reprojected by the engine) over the relief of the Copernicus DEM (`terrain` of a `.tif`: floats in longitudes and
latitudes, about 30 m). `ALTITUDES` shows the DEM's altitudes colored by a ramp in place of the image."""

from isard_map import Map

SENTINEL = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/31/T/GL/2025/8/S2A_31TGL_20250808_0_L2A/TCI.tif"
DEM = "https://opentopography.s3.sdsc.edu/raster/COP30/COP30_hh/Copernicus_DSM_10_N45_00_E006_00_DEM.tif"
ATTRIBUTION = "Copernicus Sentinel-2 data 2025 (ESA); Copernicus DEM GLO-30 (ESA, Airbus), OpenTopography"
ALTITUDES = False

m = Map(
    center=(6.865, 45.84),
    zoom=11.3,
    pitch=62,
    bearing=200,
    basemap="osm-positron",
    terrain={"url": DEM},
    projection="mercator",
)
if ALTITUDES:
    ramp = [
        [400, "#2f6b3a"],
        [1200, "#9fb86b"],
        [2000, "#d9c58b"],
        [2800, "#a5826a"],
        [3600, "#f2f2f2"],
        [4800, "#ffffff"],
    ]
    m.add("raster", url=DEM, ramp=ramp, opacity=0.9, attribution=ATTRIBUTION)
else:
    m.add("raster", url=SENTINEL, attribution=ATTRIBUTION)
m
