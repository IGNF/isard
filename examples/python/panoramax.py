"""Panoramax: the open street-level photos of the IGN and OpenStreetMap France over Paris in 3D. Their sequences and
photos drawn from Panoramax's own style (`vector_tiles(style=panoramax_style())`) over the city of OpenFreeMap's Liberty
style; a photo clicked read from its STAC API (`panoramax_picture`) and standing where it was taken, facing its way
(`add_photo`), the camera above and behind it."""

import math

from isard_map import Map, ref

# A flat photo taken from a survey car by the Place de l'Opéra, facing east
FIRST = "c65dc14c-bb7f-40e2-9c2e-6a7dacbf40c6"

# Panoramax's dots and lines thinner: its photos follow each other every few metres
SMALLER = {
    "geovisio_pictures": {"circle-radius": ["interpolate", ["linear"], ["zoom"], 15, 2, 18, 4, 21, 7]},
    "geovisio_sequences": {"line-width": ["interpolate", ["linear"], ["zoom"], 10, 1, 16, 3, 20, 4]},
}

m = Map(center=(2.3336, 48.87), zoom=17.6, pitch=68, bearing=40, basemap="none")
city = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))

city.vectors(roofs="generated").set_paint_property("building-3d", "fill-extrusion-opacity", 1)
city.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
city.labels()

isard = m.module("isard")
photos = m.vector_tiles(style=isard.panoramax_style()).vectors()

for layer, paint in SMALLER.items():
    for name, value in paint.items():
        photos.set_paint_property(layer, name, value)


def ahead(picture, metres):
    """The point `metres` ahead of where a photo was taken, the way it looks"""
    lon, lat = picture["lonLat"]
    heading = math.radians(picture["heading"])
    north, east = metres * math.cos(heading), metres * math.sin(heading)
    return [lon + east / (111320 * math.cos(math.radians(lat))), lat + north / 111320]


shown = {}


def show(picture):
    """A photo standing where it was taken, in place of the one before, 15 metres ahead of its camera; seen from above
    and behind it, looking its way"""
    if "layer" in shown:
        shown["layer"].remove()
    shown["layer"] = m.add_photo(
        url=picture["images"]["sd"],
        lon_lat=picture["lonLat"],
        heading=picture["heading"],
        projection=picture["projection"],
        fov=picture["fov"],
        distance=15,
    )
    m.set_camera(center=ahead(picture, 25), zoom=18.6, pitch=70, bearing=picture["heading"])
    print(f"{picture['date'][:10]} · {picture['producer']} · {picture['license']} · {picture['images']['thumbnail']}")


def clicked(hit):
    """A photo's dot clicked: that photo"""
    feature = hit and hit["feature"]
    if feature and feature.get("layer") == "geovisio_pictures" and feature["properties"].get("id"):
        isard.panoramax_picture(feature["properties"]["id"], then=show)


m.on("click", lambda click: m.pick_feature(click["point"], {"layers": [photos], "radius": 4}, then=clicked))
# From there, the eye in the photo's place, the photo left of a line and the 3D map right of it:
# m.set_first_person(lon_lat=picture["lonLat"], height=2, bearing=picture["heading"], fov=…)
# m.set_swipe(position=…, layers=[shown["layer"]])

isard.panoramax_picture(FIRST, then=show)
m
