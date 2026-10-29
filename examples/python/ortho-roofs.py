"""An ortho on the roofs: the IGN's orthophotos draped on the roofs of Bâtiments 3D (its untextured buildings, a beta)
around the Opéra, over the Plan IGN on the ground. The orthophotos are a raster layer off the ground (`ground=False`:
its tiles load as the ground's would, drawn on the buildings only), laid on the faces looking up (`drape`), or on the
walls too (`faces="all"`). The buildings' heights are altitudes, hence the relief."""

from isard_map import Map

m = Map(
    center=(2.3322, 48.8705),
    zoom=17.3,
    pitch=55,
    bearing=-20,
    # The streets and the places on the ground, the photos on the roofs
    basemap="ign-plan",
    # The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
    terrain={"model": "ign"},
)
isard = m.module("isard")

# Off the ground: drawn on the buildings it is draped on only
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
buildings = m.js.add_tiles3d(isard.batiments3d(color="#d0d0d0", drape={"raster": ortho}))
# The walls too: buildings.set_drape({"raster": ortho, "faces": "all"}); none: buildings.set_drape(None)
m
