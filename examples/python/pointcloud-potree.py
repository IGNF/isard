"""A Potree point cloud: iTowns' sample lion (Potree 2.0, Brotli, 4 million points), read by ranges and decoded in the
workers, stood in the Tuileries by a Transverse Mercator of its own (its crs)."""

from isard_map import Map, js

m = Map(center=(2.32902, 48.86345), zoom=20.8, pitch=65, bearing=0, projection="mercator")
lion = m.add(
    "pointcloud",
    url="https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/pointclouds/potree2.0/lion/metadata.json",
    crs=js("isard.transverseMercator({ lon0: 2.329, k0: 1, x0: 0, y0: -5414437 })"),
    geoid=False,
    color_by="rgb",
)
m
