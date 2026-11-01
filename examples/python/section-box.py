"""A section box: buildingSMART's sample building (its architecture, its structure, its ventilation), its garden and
the terrain around it, IFC files read in the page by isard's `load_ifc` (web-ifc), each placed by its own
georeferencing, cut by a box (`set_clip_box`). What lies inside the box is cut, all around it stays: from 1.5 m above
the floor up, the roof and the top of the walls taken away, the rooms seen from above, the walls' sections filled;
`cut="outside"` keeps what lies inside it only, as a BIM viewer's section box. Its handles size it (a disc on each
face) and move it (the one at its middle); `m.on("clipbox", fn)` tells each change. `m.set_first_person(...)` stands
inside, the eye looking all around, up to the sky."""

from isard_map import Map

FILES = (
    "https://raw.githubusercontent.com/buildingSMART/Certification-datasets/main/"
    "IFC%204.0.2.1%20(IFC%204%20ADD2%20TC1)/Simple-Scene/"
)
# The building's files and their storeys, and its garden and the terrain around it: the ground it stands on
DISCIPLINES = {
    "Building-Architecture": 2,
    "Building-Structural": 2,
    "Building-Hvac": 2,
    "Building-Landscaping": 1,
    "Infra-Landscaping": 1,
}
# The building's map conversion: 1.3 m above the sea, its floor 3.55 m under it
ELEVATION = 1.3

m = Map(center=(179.0801, -8.46221), zoom=21.2, pitch=55, bearing=20, max_pitch=85, basemap="osm-liberty")
isard = m.module("isard")


def read(name, storeys):
    """A file placed by its map conversion (handles to its place in the page), its storeys meshed there"""
    model = isard.load_ifc(f"{FILES}{name}.ifc")
    place = model.get("place")
    instance = {"lon_lat": place.get("lon_lat"), "heading": place.get("heading"), "altitude": place.get("elevation")}
    for k in range(storeys):
        m.add_models(data=model.get("storeys").at(k).load(), instances=[instance], altitude_reference="sea")
    return place


place = [read(name, storeys) for name, storeys in DISCIPLINES.items()][0]
# Over the building, along its walls, from 1.5 m above its floor to over its roof: a plan's cut
m.set_clip_box(
    position=place.get("lon_lat"),
    altitude=ELEVATION - 3.55 + 1.5,
    altitude_reference="sea",
    size=[16, 20, 6],
    heading=place.get("heading"),
    cut="inside",
    handles=True,
)
m
