"""A BIM building: a COLLADA model (iTowns' sample building, exported from Blender) read by the models layer
(`add_models(url=..., format="collada")`: its meshes, its materials' colors and textures, its up axis and unit) and set
on the IGN's orthophotos and relief, turned to lie along the orthophoto's building. The orthophotos
can be draped on it (`set_drape`): a raster layer off the ground (`ground=False`), drawn on the model only."""

from isard_map import Map

BUILDING = "https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae"

m = Map(center=(4.2165, 44.8441), zoom=18.2, pitch=60, bearing=180, basemap="ign-ortho", terrain="ign")

# On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
building = m.add_models(
    url=BUILDING, format="collada", instances=[{"lon_lat": [4.2165, 44.844], "heading": 36, "scale": 1.2}]
)
# Off the ground: drawn on the model it is draped on only
isard = m.module("isard")
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
# On its roofs: building.set_drape({"raster": ortho}); every face: {"raster": ortho, "faces": "all"}
m
