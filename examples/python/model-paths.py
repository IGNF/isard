"""Models along paths: Cesium's milk trucks going round the Place Charles-de-Gaulle at 30 km/h and people walking round
the Arc de Triomphe, each along its path at the map's time (instances with a `path`), turned along it, their
animations played with the clock (`animation`: the wheels, the steps), the clock running its loop again and again
(`play`). Over a 3D vector map: OpenFreeMap's Liberty style as geometry, its buildings raised (the arch among them),
the trees, lamps and street names."""

import math

from isard_map import Map, ref

CENTER = (2.29504, 48.87378)
RADIUS = 62  # metres from the Arc de Triomphe
LAP = 2 * math.pi * RADIUS / (30 / 3.6) * 1000  # a truck's lap at 30 km/h, in milliseconds
LOOP = 4 * LAP  # the clock's loop: four laps of the trucks, one of the walkers
WALK = 1.4 * LOOP / 1000 / (2 * math.pi)  # the walkers' circle at 1.4 m/s
STEPS, TRUCKS, WALKERS = 90, 12, 10
SAMPLES = "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models"
TRUCK = f"{SAMPLES}/CesiumMilkTruck/glTF-Binary/CesiumMilkTruck.glb"
WALKER = f"{SAMPLES}/CesiumMan/glTF-Binary/CesiumMan.glb"


def around(radius: float, a: float) -> list[float]:
    """The point at `radius` metres from the arch, at angle `a` (radians from the east, anticlockwise)"""
    east = radius * math.cos(a) / (111_320 * math.cos(math.radians(CENTER[1])))
    return [CENTER[0] + east, CENTER[1] + radius * math.sin(a) / 110_540]


def circle(radius: float, laps: int, start: float, way: int = 1) -> dict:
    """`laps` laps of a circle over the clock's loop, from `start` (a fraction of a lap), anticlockwise (`way` 1) or not"""
    count = laps * STEPS + 1
    return {
        "points": [around(radius, (start + way * i / STEPS) * 2 * math.pi) for i in range(count)],
        "times": [i / (count - 1) * LOOP for i in range(count)],
    }


trucks = [{"path": circle(RADIUS, 4, k / TRUCKS), "scale": 1.5} for k in range(TRUCKS)]
walkers = [{"path": circle(WALK, 1, k / WALKERS, -1)} for k in range(WALKERS)]

m = Map(center=CENTER, zoom=17.6, pitch=55, bearing=-30, basemap="none", time=0)
# The city as geometry: the buildings with roofs generated from their outlines, opaque; its trees, lamps and names
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
tiles.vectors(roofs="generated").set_paint_property("building-3d", "fill-extrusion-opacity", 1)
tiles.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
tiles.lamps()
tiles.labels()
# The wheels turning as fast as the trucks go, the walkers' steps at their pace
m.add_models(url=TRUCK, instances=trucks, animation={"clock": True, "speed": 2.6})
m.add_models(url=WALKER, instances=walkers, animation={"clock": True, "speed": 1})
m.play(range=[0, LOOP], speed=1)
m
