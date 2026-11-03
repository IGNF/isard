"""A virtual point cloud: four tiles of the IGN's LiDAR HD in the heart of Paris (Licence Ouverte), four COPC files on
the Géoplateforme listed in a Virtual Point Cloud (`paris.vpc`: a STAC ItemCollection, as PDAL wrench and QGIS write
it), read here and given to the page (`vpc_files`): the files in view opened, those nearest the center first,
traversed as one. Colored by class, Eye-Dome Lighting on, over the orthophoto and the relief."""

import json
import pathlib

from isard_map import Map

VPC = pathlib.Path(__file__).parent.parent / "vpc" / "paris.vpc"

m = Map(
    center=(2.3459, 48.8563),
    zoom=15.6,
    pitch=55,
    bearing=-20,
    basemap="ign-ortho",
    terrain="ign",
    projection="mercator",
)
files = m.module("isard").vpc_files(json.loads(VPC.read_text()))
cloud = m.js.add_point_cloud(files=files, min_zoom=0, color_by="classification", edl=True)
m
