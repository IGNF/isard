"""A square of Paris captured as 9.98 million Gaussian splats, cut into 3D Tiles with levels of detail by
`bun run splats:tiles`: the detail the view needs drawn only. No basemap: the scene is not georeferenced.
Splats: © their authors, CC BY 4.0."""

from isard_map import Map

TILESET = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v2/splats/martyrs/tileset.json"

m = Map(center=(2.3488, 48.8534), zoom=17.5, pitch=35, bearing=30, basemap="none", projection="mercator")
m.add_tiles3d(TILESET)
m
