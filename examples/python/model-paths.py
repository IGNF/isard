"""Models along paths: Kenney's vans driving loops of a few blocks in the 8th arrondissement (OpenStreetMap's
streets) and people walking round the Arc de Triomphe, each along its path at the map's time (instances with a `path`),
turned along it, their animations played with the clock (`animation`: the wheels, the steps), the clock running its loop
again and again (`play`). Over a 3D vector map: OpenFreeMap's Liberty style as geometry, its buildings raised (the arch
among them), the trees, lamps and street names. The walkers: Cesium Man, © 2017 Cesium, CC BY 4.0; the vans: Kenney
(Car Kit), CC0."""

import heapq
import itertools
import json
import math
import pathlib

from isard_map import Map, ref

CENTER = (2.29504, 48.87378)
LOOP = 180_000  # the clock's loop, in milliseconds: a few laps of each van, one of the walkers
SPEED = 30 / 3.6  # about 30 km/h
WALK = 1.4 * LOOP / 1000 / (2 * math.pi)  # the walkers' circle at 1.4 m/s
STEPS, VANS, WALKERS = 90, 1000, 10
NORTH, EAST = 110_540, 111_320 * math.cos(math.radians(48.874))  # metres a degree, at the Étoile
SAMPLES = "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models"
VAN = "https://cdn.jsdelivr.net/gh/graffkevin/isard-data@v6/van/van.glb"
WALKER = f"{SAMPLES}/CesiumMan/glTF-Binary/CesiumMan.glb"
# OpenStreetMap's streets of the 8th arrondissement and round the Étoile (ODbL): `oneway` 1 along their points
STREETS = pathlib.Path(__file__).parent.parent / "shared" / "paris-8-streets.json"


def around(radius: float, a: float) -> list[float]:
    """The point at `radius` metres from the arch, at angle `a` (radians from the east, anticlockwise)"""
    east = radius * math.cos(a) / (111_320 * math.cos(math.radians(CENTER[1])))
    return [CENTER[0] + east, CENTER[1] + radius * math.sin(a) / 110_540]


def circle(radius: float, laps: int, start: float, way: int = 1) -> dict:
    """`laps` laps of a circle over the clock's loop, from `start` (a fraction of a lap), anticlockwise or not (`way`)"""
    count = laps * STEPS + 1
    return {
        "points": [around(radius, (start + way * i / STEPS) * 2 * math.pi) for i in range(count)],
        "times": [i / (count - 1) * LOOP for i in range(count)],
    }


def length(points: list) -> float:
    """Metres along `points`"""
    return sum(math.hypot((b[0] - a[0]) * EAST, (b[1] - a[1]) * NORTH) for a, b in itertools.pairwise(points))


def key(point: list) -> tuple:
    return (point[0], point[1])


def graph_of(streets: list[dict]) -> dict:
    """The streets' graph: from each junction (a point of several streets, or a street's end), the stretches driven out
    of it, both ways but for one-way streets"""
    seen: dict = {}
    for street in streets:
        points = street["points"]
        for i, p in enumerate(points):
            seen[key(p)] = seen.get(key(p), 0) + (2 if i in (0, len(points) - 1) else 1)
    graph: dict = {}

    def add(points: list) -> None:
        if key(points[0]) == key(points[-1]):
            return
        graph.setdefault(key(points[0]), []).append({"to": key(points[-1]), "points": points, "metres": length(points)})
        graph.setdefault(key(points[-1]), [])

    for street in streets:
        points = street["points"]
        cuts = [i for i, p in enumerate(points) if i in (0, len(points) - 1) or seen[key(p)] > 1]
        for a, b in itertools.pairwise(cuts):
            add(points[a : b + 1])
            if not street["oneway"]:
                add(points[a : b + 1][::-1])
    return graph


def reach(graph: dict, start: tuple, backwards: bool) -> set:
    """The junctions reachable from `start`, along the stretches or against them"""
    into: dict = {}
    if backwards:
        for frm, edges in graph.items():
            for e in edges:
                into.setdefault(e["to"], []).append(frm)
    found, queue = {start}, [start]
    while queue:
        at = queue.pop()
        for n in into.get(at, []) if backwards else [e["to"] for e in graph.get(at, [])]:
            if n not in found:
                found.add(n)
                queue.append(n)
    return found


def random(seed: int):
    """A seeded random number in [0, 1) (mulberry32, as the TypeScript example's: the same loops)"""
    state = seed

    def imul(a: int, b: int) -> int:
        return (a * b) & 0xFFFFFFFF

    def next_number() -> float:
        nonlocal state
        state = (state + 0x6D2B79F5) & 0xFFFFFFFF
        t = imul(state ^ (state >> 15), 1 | state)
        t = ((t + imul(t ^ (t >> 7), 61 | t)) & 0xFFFFFFFF) ^ t
        return ((t ^ (t >> 14)) & 0xFFFFFFFF) / 4_294_967_296

    return next_number


def shortest(graph: dict, frm: tuple, to: tuple) -> list:
    """The shortest drive from `frm` to `to` (Dijkstra), its stretches"""
    distance, via, open_, order = {frm: 0.0}, {}, [(0.0, 0, frm)], 0
    while open_:
        metres, _, at = heapq.heappop(open_)
        if at == to:
            break
        if metres > distance.get(at, math.inf):
            continue
        for e in graph.get(at, []):
            d = metres + e["metres"]
            if d < distance.get(e["to"], math.inf):
                distance[e["to"]], via[e["to"]] = d, (at, e)
                order += 1
                heapq.heappush(open_, (d, order, e["to"]))
    route, at = [], to
    while at != frm:
        if at not in via:
            return []
        at, edge = via[at]
        route.insert(0, edge)
    return route


def loop_from(graph: dict, start: tuple, next_number, stretches: int) -> list:
    """A loop from `start`: a few stretches at random (no turning back), then the shortest drive back to it"""
    out, at, frm = [], start, None
    for _ in range(stretches):
        edges = graph.get(at, [])
        choices = [e for e in edges if e["to"] != frm] or edges
        if not choices:
            break
        edge = choices[math.floor(next_number() * len(choices))]
        out.append(edge)
        frm, at = at, edge["to"]
    return out + shortest(graph, at, start)


def lane(edges: list, metres: float) -> list:
    """The points of `edges` one after another, `metres` to the right of the street's middle (the lane driven)"""
    points = [p for i, e in enumerate(edges) for p in (e["points"] if i == 0 else e["points"][1:])]
    out = []
    for i, (lon, lat) in enumerate(points):
        a, b = points[max(0, i - 1)], points[min(len(points) - 1, i + 1)]
        dx, dy = (b[0] - a[0]) * EAST, (b[1] - a[1]) * NORTH
        d = math.hypot(dx, dy) or 1
        out.append([lon + dy / d * metres / EAST, lat - dx / d * metres / NORTH])
    return out


def vehicles(streets: list[dict], count: int, seed: int = 7) -> list[dict]:
    """`count` vans, each driving its own loop again and again over the clock's loop, at about `SPEED` (each a little
    faster or slower, so that a whole number of laps fills the loop)"""
    graph = graph_of(streets)
    next_number = random(seed)
    middle = max(graph, key=lambda k: len(graph[k]))
    ahead, back = reach(graph, middle, False), reach(graph, middle, True)
    kept = {
        k: [e for e in edges if e["to"] in ahead and e["to"] in back]
        for k, edges in graph.items()
        if k in ahead and k in back
    }
    junctions = list(kept)
    vans = []
    for _ in range(count):
        start = junctions[math.floor(next_number() * len(junctions))]
        points = lane(loop_from(kept, start, next_number, 3 + math.floor(next_number() * 4)), 2.5)
        metres = length(points)
        laps = max(1, math.floor(SPEED * LOOP / 1000 / metres + 0.5))
        lap = LOOP / laps
        along = list(itertools.accumulate((length([a, b]) for a, b in itertools.pairwise(points)), initial=0.0))
        path = [p for k in range(laps) for p in (points if k == 0 else points[1:])]
        times = [k * lap + d / metres * lap for k in range(laps) for d in (along if k == 0 else along[1:])]
        vans.append({"path": {"points": path, "times": times}, "heading": 0, "scale": 1})
    return vans


streets = [
    {"points": f["geometry"]["coordinates"], "oneway": f["properties"]["oneway"] == 1}
    for f in json.loads(STREETS.read_text())["features"]
]
vans = vehicles(streets, VANS)
walkers = [{"path": circle(WALK, 1, k / WALKERS, -1)} for k in range(WALKERS)]

m = Map(center=CENTER, zoom=16.8, pitch=55, bearing=-30, basemap="none", time=0)
# The city as geometry: the buildings with roofs generated from their outlines, opaque; its trees, lamps and names
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
tiles.vectors(roofs="generated").set_paint_property("building-3d", "fill-extrusion-opacity", 1)
tiles.trees(colors={"crown": [0.2, 0.42, 0.12, 1]})
tiles.lamps()
tiles.labels()
# The wheels turning as fast as the vans go, the walkers' steps at their pace
m.add_models(url=VAN, instances=vans, animation={"clock": True, "speed": 2.4})
m.add_models(url=WALKER, instances=walkers, animation={"clock": True, "speed": 1})
m.play(range=[0, LOOP], speed=1)
m
