"""LiDAR HD over France: the IGN's survey of the whole country, finer as the camera comes down. From the whole country
to zoom 14, one of its models shaded (the Géoplateforme's WMTS: `MODEL`, the surface, the ground or the heights) under the survey's footprints as cartes.gouv.fr shows
them (`LIDAR_HD_FOOTPRINTS`: its blocks, then its tiles); from zoom 14, the points of the tiles of a square
kilometre around the center (`lidarHd()`, made in the page: their COPC files opened as the camera moves, the nearest
first, traversed as one). `m.fly_to` takes the camera to a place."""

from isard_map import Map, ref

# The model shaded: "MNS" (the surface: roofs and trees), "MNT" (the bare ground) or "MNH" (the heights above it)
MODEL = "MNS"

m = Map(center=(2.6, 46.6), zoom=5.4, basemap="ign-plan-grey", terrain="ign", projection="mercator")
isard = m.module("isard")
m.js.add_raster(
    isard.geoplateforme_wmts(
        f"IGNF_LIDAR-HD_{MODEL}_ELEVATION.ELEVATIONGRIDCOVERAGE.SHADOW", matrix_set="PM_0_18", opacity=0.85
    )
)
m.vector_tiles(style=ref("LIDAR_HD_FOOTPRINTS.blocks"), attribution=ref("IGN_ATTRIBUTION")).raster()
m.vector_tiles(style=ref("LIDAR_HD_FOOTPRINTS.tiles"), attribution=ref("IGN_ATTRIBUTION")).raster(min_zoom=11)
cloud = m.js.add_point_cloud(isard.lidar_hd(min_zoom=14))
# Notre-Dame de Paris, in points: m.fly_to((2.3499, 48.853), zoom=17.2, pitch=60, bearing=-60)
m
