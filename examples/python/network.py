"""Travel times on hover: the streets of the IGN's BD TOPO (Géoplateforme WFS) as a network layer, over PLAN.IGN, the
walking time from the cursor to every node worked out in Python (Dijkstra), handed to the map in one call."""

import heapq
import math

from isard_map import Map, geoplateforme_wfs

BOX = (2.405, 48.835, 2.445, 48.857)
# Walking speed, metres per second
WALK = 1.25

m = Map(center=(2.425, 48.846), zoom=15, basemap="ign-plan-grey-vector", projection="mercator")


def metres(a, b):
    """The distance between two points, metres (flat: a few kilometres)"""
    k = math.cos(math.radians(a[1]))
    return math.hypot((b[0] - a[0]) * k, b[1] - a[1]) * 111_320


# The graph: a node per distinct end of a street, an edge per street, along its line
roads = geoplateforme_wfs("BDTOPO_V3:troncon_de_route", BOX)
lines = [[p[:2] for p in g.coords] for g in roads.geometry if g is not None and g.geom_type == "LineString"]
index: dict[tuple[float, float], int] = {}
positions: list[tuple[float, float]] = []


def node(point):
    """The node at a street's end, made if new"""
    key = (round(point[0], 7), round(point[1], 7))
    if key not in index:
        index[key] = len(positions)
        positions.append(point)
    return index[key]


ends = [(node(line[0]), node(line[-1])) for line in lines]
lengths = [sum(metres(a, b) for a, b in zip(line, line[1:], strict=False)) for line in lines]
starts = [0]
for line in lines:
    starts.append(starts[-1] + len(line))

# Seconds to walk each edge, either way
costs = [t for length in lengths for t in (length / WALK, length / WALK)]
network = m.add_network(
    nodes=[c for p in positions for c in p],
    edges=[n for edge in ends for n in edge],
    lines={"start": starts, "points": [c for line in lines for p in line for c in p]},
    costs=costs,
    max=1200,
    contour=120,
    width=[[13, 1.5], [17, 5]],
    halo=30,
)

# Adjacency, for the runs: the other end of each edge and its seconds
around: list[list[tuple[int, float]]] = [[] for _ in positions]
for (a, b), length in zip(ends, lengths, strict=True):
    around[a].append((b, length / WALK))
    around[b].append((a, length / WALK))


def times(source, start):
    """Seconds from a node (reached in `start` seconds) to every node, -1 where none goes (a plain Dijkstra)"""
    best = [math.inf] * len(positions)
    best[source] = start
    heap = [(start, source)]
    while heap:
        time, n = heapq.heappop(heap)
        if time > best[n]:
            continue
        for other, cost in around[n]:
            if time + cost < best[other]:
                best[other] = time + cost
                heapq.heappush(heap, (time + cost, other))
    return [t if t < math.inf else -1 for t in best]


shown = {"source": None}


def walk(lon_lat):
    """The times from the node nearest to a point, sent when it is another node"""
    if not positions:
        return
    distance, source = min((metres(lon_lat, p), i) for i, p in enumerate(positions))
    if source != shown["source"]:
        shown["source"] = source
        network.set_values(times(source, distance / WALK))


m.on("hover", lambda hover: hover["lonLat"] and walk(hover["lonLat"]))
walk((2.425, 48.846))
m
