"""A LiDAR HD point cloud (the IGN, COPC) of the Île de la Cité, colored by its classes, Eye-Dome Lighting on, over
the orthophoto and the relief."""

from isard_map import Map

m = Map(
    center=(2.3497, 48.8531),
    zoom=17.2,
    pitch=60,
    bearing=-60,
    basemap="ign-ortho",
    terrain="ign",
    projection="mercator",
    tiles3d=True,
)
cloud = m.add(
    "pointcloud",
    url="https://data.geopf.fr/telechargement/download/LiDARHD-NUALID/NUALHD_1-0__LAZ_LAMB93_KE_2025-06-06/LHD_FXX_0652_6862_PTS_LAMB93_IGN69.copc.laz",
    color_by="classification",
    edl=True,
    point_budget=2_000_000,
)
m
