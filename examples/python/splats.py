"""Gaussian splats in 3D Tiles: a grain elevator captured as 2.8 million splats (glTF `KHR_gaussian_splatting`,
compressed in SPZ), read as other 3D Tiles: the tiles of the view's detail, each one's splats blended back to front.
Sample of the 3DGS plugin of 3d-tiles-renderer (William Liu, Apache-2.0)."""

from isard_map import Map

TILESET = "https://raw.githubusercontent.com/WilliamLiu-1997/3D-Tiles-RendererJS-3DGS-Plugin/main/data/Elevator-3dtiles/tileset.json"

m = Map(center=(147.16508, -38.38916), zoom=19.3, pitch=62, bearing=20, basemap="osm-positron", projection="mercator")
m.add_tiles3d(TILESET)
m
