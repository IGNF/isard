"""An EPT point cloud: the USGS's LiDAR of Los Angeles (2016, 75 billion points, 3DEP, public domain), read by its
ept.json as the camera moves; downtown, colored by its classes, Eye-Dome Lighting on."""

from isard_map import Map

m = Map(center=(-118.2437, 34.0522), zoom=16.5, pitch=60, bearing=30, projection="mercator")
cloud = m.add(
    "pointcloud",
    url="https://s3-us-west-2.amazonaws.com/usgs-lidar-public/USGS_LPC_CA_LosAngeles_2016_LAS_2018/ept.json",
    color_by="classification",
    edl=True,
    point_budget=2_000_000,
)
m
