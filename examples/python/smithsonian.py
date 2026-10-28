"""A museum piece: the Space Shuttle Discovery as the Smithsonian scanned it (Smithsonian 3D, CC0: a Draco-compressed
GLB of 150,000 triangles and textures 2048 pixels across, next to the TypeScript example), at full size on the apron of
the Steven F. Udvar-Hazy Center, in Virginia, whose hangar keeps it; the museum and its surroundings from OpenFreeMap's
Liberty style as geometry (`vectors()`), in the light of a spring afternoon. The shuttle under the cursor is told."""

import datetime
import pathlib

from isard_map import Map, ref

DISCOVERY = pathlib.Path(__file__).parent.parent / "smithsonian" / "discovery.glb"

m = Map(
    center=(-77.44258, 38.91236),
    zoom=19,
    pitch=64,
    bearing=-35,
    basemap="none",
    projection="mercator",
    # A spring afternoon in Virginia: the shuttle's shadow on the apron
    sun={"date": datetime.datetime(2026, 4, 12, 19, 0)},
)

tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
tiles.vectors(roofs="generated")
tiles.labels()

# The scan stands on its belly along its z axis: pitched up a quarter turn, its nose to the north-east
m.add_models(data=DISCOVERY.read_bytes(), instances=[{"lon_lat": [-77.4427, 38.91228], "heading": 30, "pitch": 90}])

m.on("hoverfeature", lambda event: event["hit"] and print("Orbiter OV-103, Discovery: 39 flights, 1984 to 2011"))
m
