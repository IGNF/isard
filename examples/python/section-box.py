"""A section box: the KIT's FZK-Haus, a house of two storeys under a gabled roof, its IFC file read in the page by
isard's `load_ifc` (web-ifc) and set on its plot in Karlsruhe (its `IfcSite`'s latitude, longitude and true north), cut
by a volume (`set_clip_volume`): a box, a cylinder or a prism on a polygon. What lies inside it is cut, all around it
stays: from 1.2 m above the ground floor up, the roof and the attic taken away, the rooms seen from above, the walls'
sections filled; `cut="outside"` keeps what lies inside it only, as a BIM viewer's section box. Its handles size it (a
disc on each of a box's faces, on a cylinder's rim, on each of a polygon's vertices, on its top and bottom) and move it
(the one at its middle); `m.on("clipvolume", fn)` tells each change. `m.set_first_person(...)` stands inside, the eye
looking all around, up to the sky."""

import math

from isard_map import Map

HOUSE = "https://raw.githubusercontent.com/ThatOpen/engine_web-ifc/main/tests/ifcfiles/public/AC20-FZK-Haus.ifc"
# Its site: where its origin stands, its true north (degrees clockwise from north)
ORIGIN = (8.436539, 49.100435)
HEADING = -50
# Its storeys: the plot, the ground floor, the attic and the roof
STOREYS = 3

m = Map(center=(8.43668, 49.10044), zoom=20.8, pitch=55, bearing=20, max_pitch=85, basemap="osm-liberty")

# Read in the page, its storeys meshed there and given to the map as handles
model = m.module("isard").load_ifc(HOUSE)
instance = {"lon_lat": ORIGIN, "heading": HEADING}
for k in range(STOREYS):
    m.add_models(data=model.get("storeys").at(k).load(), instances=[instance])

# The house's middle: 11.9 m east and 1.75 m north of the file's origin, at a corner of its plot
middle = (
    ORIGIN[0] + 11.9 / (111320 * math.cos(math.radians(ORIGIN[1]))),
    ORIGIN[1] + 1.75 / 110574,
)
# A box over the house, along its walls, from 1.2 m above its ground floor to over its roof: a plan's cut. A cylinder
# around it: shape="cylinder", radius=8 in place of width, length and heading; a plot: shape="polygon",
# polygon=[[lon, lat], ...] (3 to 16 vertices) in place of position
m.set_clip_volume(
    shape="box",
    position=middle,
    altitude=1.2,
    width=14,
    length=12,
    height=7,
    heading=HEADING,
    cut="inside",
    handles=True,
)
m
