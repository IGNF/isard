"""A BIM building: a COLLADA model (iTowns' sample building, exported from Blender) read into a glTF binary in the
page (`load_collada` of `isard/formats`: its meshes, its materials' colors and textures, its up axis and unit) and set
on the IGN's orthophotos and relief (`add_models`), turned to lie along the orthophoto's building. The orthophotos
can be draped on it (`set_drape`): a raster layer off the ground (`ground=False`), drawn on the model only."""

from isard_map import Map

BUILDING = "https://raw.githubusercontent.com/iTowns/iTowns2-sample-data/master/models/collada/building.dae"

m = Map(center=(4.2165, 44.8441), zoom=18.2, pitch=60, bearing=180, basemap="ign-ortho", terrain="ign")

data = m.module("isard/formats").load_collada(BUILDING)
# On the ground under it, turned 36° and a fifth larger, as iTowns' example sets it
building = m.add_models(data=data, instances=[{"lon_lat": [4.2165, 44.844], "heading": 36, "scale": 1.2}])
# Off the ground: drawn on the model it is draped on only
isard = m.module("isard")
ortho = m.add_raster(isard.geoplateforme_wmts("ORTHOIMAGERY.ORTHOPHOTOS", format="image/jpeg", ground=False))
# On its roofs: building.set_drape({"raster": ortho}); every face: {"raster": ortho, "faces": "all"}
m
