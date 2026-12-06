"""3D Tiles in Draco: a piece of the Lille photomesh (Métropole Européenne de Lille, 2020, 5 cm, Licence Ouverte 2.0)
around the Grand Place, its geometry compressed with Draco, over the IGN orthophoto."""

from isard_map import Map

LILLE_DRACO = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v12/tiles3d/lille-draco/tileset.json"

m = Map(center=(3.0635, 50.6366), zoom=17, pitch=55, bearing=30, basemap="ign-ortho", projection="mercator")
m.add_tiles3d(LILLE_DRACO, max_screen_space_error=8)
m
