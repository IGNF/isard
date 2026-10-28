"""glTF models: a wind turbine (a small GLB next to the TypeScript example) drawn at a row of positions on the IGN
relief, one instanced draw, each instance standing on the ground and facing the wind; Cesium's milk truck (Khronos glTF
sample, textured) from GitHub. The instance under the cursor is told."""

import pathlib

from isard_map import Map

TURBINE = pathlib.Path(__file__).parent.parent / "models" / "wind-turbine.glb"
TRUCK = "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/CesiumMilkTruck/glTF-Binary/CesiumMilkTruck.glb"

m = Map(
    center=(2.8, 44.1852),
    zoom=15.7,
    pitch=62,
    bearing=30,
    basemap="osm-liberty",
    terrain={"model": "ign", "exaggeration": 1.5, "max_zoom": 14},
    projection="mercator",
)

# A row of turbines across the plateau, 250 m apart, the rotors facing the south-west wind
turbines = [
    {"lon_lat": [2.7955 + i * 0.0025, 44.183 + i * 0.0013], "heading": 225, "scale": 0.9 + 0.05 * (i % 3)}
    for i in range(7)
]
m.add_models(data=TURBINE.read_bytes(), instances=turbines)
m.add_models(
    url=TRUCK,
    instances=[{"lon_lat": [2.7992 + i * 0.0003, 44.1846 + i * 0.00015], "heading": 60, "scale": 3} for i in range(3)],
)

# The instance under the cursor: its number in its layer
m.on("hoverfeature", lambda event: event["hit"] and print(f"Instance {event['hit']['index'] + 1}"))
m
