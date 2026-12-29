"""Measure: lengths, areas and heights in space on what is drawn, the roofs of Bâtiments 3D (3D Tiles) as the IGN
relief, around the Tour Montparnasse. A click picks the point the scene shows there (`pick_surface`: its position and
its height above the relief, whatever the layer); its altitude is the relief's (`altitude_above_sea`) and that height.
By mode, the points make a line (each segment's length in space and rise), a polygon (its area on the ground and in
space: a sloping roof's own surface, its perimeter) or each one a height (its line down to the ground). What is
measured is drawn in space (`add_lines` with `altitude_reference="ground"`), hidden by the buildings in front of it,
and its figures printed. Built on the map's API alone: an application's tool, not a layer of the engine."""

import itertools
import math

from isard_map import Map, ref

# What the points measure: "distance" (a line's lengths), "area" (a polygon's) or "height" (each point's above the
# ground)
MODE = "distance"
RADIUS = 6371008.8

m = Map(
    center=(2.3219, 48.8421),
    zoom=16,
    pitch=55,
    bearing=30,
    basemap="none",
    # The ground at its altitude (the IGN's RGE ALTI): the buildings' heights are altitudes
    terrain={"model": "ign"},
)
tiles = m.vector_tiles(style=ref("OPENFREEMAP_STYLES.liberty"))
tiles.vectors(buildings3d=m.module("isard").batiments3d(color="#ddd8cc"))
tiles.labels()

# The points picked: where, their height above the relief (to draw them there), their altitude above the sea
points = []


def metres(a, b):
    """Metres between two points on the ground (haversine)"""
    (lon1, lat1), (lon2, lat2) = a, b
    h = (
        math.sin(math.radians(lat2 - lat1) / 2) ** 2
        + math.cos(math.radians(lat1)) * math.cos(math.radians(lat2)) * math.sin(math.radians(lon2 - lon1) / 2) ** 2
    )
    return 2 * RADIUS * math.asin(math.sqrt(h))


def segment(a, b):
    """A segment's lengths: along the ground, up (or down) and in space"""
    ground = metres(a["lon_lat"], b["lon_lat"])
    rise = b["altitude"] - a["altitude"]
    return ground, rise, math.hypot(ground, rise)


def length_text(value):
    """Metres to the decimetre, kilometres past 1 km"""
    return f"{value / 1000:.2f} km" if abs(value) >= 1000 else f"{value:.1f} m"


def area_text(m2):
    """Square metres to the square metre, hectares past 1 ha"""
    return f"{m2 / 10_000:.2f} ha" if m2 >= 10_000 else f"{round(m2):,} m²"


def area(ring):
    """A polygon's area on the ground and in space (Newell's: a sloping roof's own surface), its perimeter in space"""
    lon0, lat0 = ring[0]["lon_lat"]
    degree = metres((0, 0), (0, 1))
    east = degree * math.cos(math.radians(lat0))
    p = [((q["lon_lat"][0] - lon0) * east, (q["lon_lat"][1] - lat0) * degree, q["altitude"]) for q in ring]
    edges = list(zip(p, p[1:] + p[:1], strict=True))
    nx = sum((ay - by) * (az + bz) for (_, ay, az), (_, by, bz) in edges)
    ny = sum((az - bz) * (ax + bx) for (ax, _, az), (bx, _, bz) in edges)
    nz = sum((ax - bx) * (ay + by) for (ax, ay, _), (bx, by, _) in edges)
    perimeter = sum(segment(a, b)[2] for a, b in zip(ring, ring[1:] + ring[:1], strict=True))
    return abs(nz) / 2, math.hypot(nx, ny, nz) / 2, perimeter


def figures():
    """What the points measure, in words"""
    if not points:
        return "No point yet"
    first, last = points[0], points[-1]
    if MODE == "height":
        return f"{length_text(last['height'])} above the ground (altitude {length_text(last['altitude'])})"
    if MODE == "area":
        if len(points) < 3:
            return f"{len(points)} point(s): three at least for an area"
        ground, space, perimeter = area(points)
        return f"{area_text(space)} in space · {area_text(ground)} on the ground · perimeter {length_text(perimeter)}"
    if len(points) == 1:
        return f"Altitude {length_text(first['altitude'])} ({length_text(first['height'])} above the ground)"
    lengths = [segment(a, b) for a, b in itertools.pairwise(points)]
    ground = sum(s[0] for s in lengths)
    space = sum(s[2] for s in lengths)
    rise = last["altitude"] - first["altitude"]
    return f"{length_text(space)} in space · {length_text(ground)} along the ground · ↕ {length_text(rise)} from the first point"


def line_of(ring):
    """A line in space through points, each at its height above the relief"""
    coordinates = [[*p["lon_lat"], p["height"]] for p in ring]
    return {"type": "Feature", "properties": {}, "geometry": {"type": "LineString", "coordinates": coordinates}}


def path():
    """What is drawn of the points by mode: the line, the polygon closed, or each point's line down to the ground"""
    if MODE == "height":
        features = [line_of([p, {**p, "height": 0}]) for p in points]
    else:
        ring = [*points, points[0]] if MODE == "area" and len(points) >= 3 else points
        features = [line_of(ring)] if len(ring) > 1 else []
    return {"type": "FeatureCollection", "features": features}


# A line in space, added after the buildings: those in front of it hide it (the map's own `addLines`, after the calls
# above, where Map.add_lines would put it under them)
line = m.js.add_lines(data=path(), color="#ffcc33", width=4, altitude_reference="ground")


def update():
    """The line and the figures, after a point is added or taken away"""
    line.set_data(path())
    print(figures())


def undo():
    """The last point taken away"""
    points.pop()
    update()


def clear():
    """All the points taken away"""
    points.clear()
    update()


def measured(hit, ground):
    """A point picked, its altitude the relief's and its height above it"""
    points.append({"lon_lat": hit["lonLat"], "height": hit["height"], "altitude": (ground or 0) + hit["height"]})
    update()


def picked(hit):
    """The relief's altitude above the sea under the point picked, if any"""
    if hit:
        m.altitude_above_sea(hit["lonLat"], then=lambda ground: measured(hit, ground))


# A click picks what the scene shows under it: a roof, a wall, the relief (nothing over the sky)
m.on("click", lambda click: m.pick_surface(click["point"], then=picked))
m
