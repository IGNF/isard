"""Models along paths: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h, each along its path at
the map's time (instances with a `path`), turned along it, the clock running a lap again and again (`play`)."""

import math

from isard_map import Map

CENTER = (2.29504, 48.87378)
RADIUS = 62  # metres from the Arc de Triomphe
LAP = 2 * math.pi * RADIUS / (30 / 3.6) * 1000  # a lap at 30 km/h, in milliseconds
STEPS, TRUCKS = 90, 12
TRUCK = (
    "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/CesiumMilkTruck/glTF-Binary/"
    "CesiumMilkTruck.glb"
)


def ring(a: float) -> list[float]:
    """The point of the ring at angle `a` (radians from the east, anticlockwise)"""
    east = RADIUS * math.cos(a) / (111_320 * math.cos(math.radians(CENTER[1])))
    return [CENTER[0] + east, CENTER[1] + RADIUS * math.sin(a) / 110_540]


trucks = [
    {
        "path": {
            "points": [ring((k / TRUCKS + i / STEPS) * 2 * math.pi) for i in range(STEPS + 1)],
            "times": [i / STEPS * LAP for i in range(STEPS + 1)],
        },
        "scale": 1.5,
    }
    for k in range(TRUCKS)
]

m = Map(center=CENTER, zoom=17.6, pitch=55, bearing=-30, basemap="ign-ortho", projection="mercator", time=0)
m.add_models(url=TRUCK, instances=trucks)
m.play(range=[0, LAP], speed=1)
m
