"""An ortho on the city's roofs: the IGN's orthophotos draped on the roofs of the buildings of a vector basemap
(OpenFreeMap's Liberty, drawn as geometry) around the Louvre. The orthophotos are a raster layer off the ground
(`ground=False`: its tiles load as the ground's would, drawn on the buildings only), laid on the faces looking up
(`drape`), or on the walls too (`faces="all"`)."""

from isard_map import Map, ref

m = Map(center=(2.3376, 48.8606), zoom=16.8, pitch=55, bearing=30, basemap="none")
isard = m.module("isard")

# Off the ground: drawn on the buildings it is draped on only
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
# The buildings with roofs generated from their outlines (the tiles have no roof shapes), the photos on them
city = tiles.vectors(roofs="generated", drape={"raster": ortho})
# The buildings opaque: the style's let the streets and their labels show through them
city.set_paint_property("building-3d", "fill-extrusion-opacity", 1)
tiles.labels()
# The walls too: city.set_drape({"raster": ortho, "faces": "all"}); none: city.set_drape(None)
m
