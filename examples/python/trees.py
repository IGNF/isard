"""Trees: the woods of the forest of Fontainebleau as 3D trees over the relief. The basemap workers scatter the trees
over the style's woods and grass (`vector_tiles().trees()`), the same ones whenever a tile comes back; the engine draws
them in one instanced draw, dense around the view's center and fewer and fewer away from it."""

from isard_map import Map

m = Map(center=(2.6615, 48.4045), zoom=16.3, pitch=72, bearing=20, basemap="osm-liberty", terrain=True)

# The trees of the basemap's data, a lighter green than the default
m.vector_tiles().trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
m
