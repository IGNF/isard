"""Panoramax 360°: a walk in the 360° photos of Panoramax along the Louvre (a survey car's sequence of the IGN's
instance), each projected onto OpenFreeMap's city around (`add_panoramas(photos=…)` of `panoramax_panoramas`). The
sequence read around its first photo (`panoramax_sequence(…, around=…)`: a day's drive, thousands of photos), the eye in
its place: the drag looks around, the wheel, Z and S go to the next photos."""

from isard_map import Map, ref

# A survey car's 360° photos of 8 May 2025, and the one the walk starts at: by the Louvre, place du Carrousel
SEQUENCE = "9fe7f3ab-14e3-4174-8731-b06e31d9577b"
START = "b0b8a672-d1a8-4625-9ae3-7a104bb98b2d"

m = Map(center=(2.3337, 48.8609), zoom=18, pitch=60, basemap="none")
city = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))

# The buildings the photos are projected onto, solid; the trees and the labels
city.vectors(roofs="generated").set_paint_property("building-3d", "fill-extrusion-opacity", 1)
city.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
city.labels()

isard = m.module("isard")


def start(pictures):
    """In the street at the first photo, once the sequence is read (the panoramas made by then)"""
    spheres = [p for p in pictures if p["projection"] == "equirectangular"]
    index = next((i for i, p in enumerate(spheres) if p["id"] == START), 0)
    panoramas.enter(index=index)
    picture = spheres[index]
    print(f"{index + 1} of {len(spheres)} · {picture['date'][:10]} · {picture['producer']} · {picture['license']}")


# Some 300 photos before the first and as many after it, as panoramas
pictures = isard.panoramax_sequence(SEQUENCE, around=START, max=600, then=start)
panoramas = m.add_panoramas(photos=isard.panoramax_panoramas(pictures), background_distance=300)
# Above the street, the photo still projected onto it: panoramas.exit(), then panoramas.show(index)
m
