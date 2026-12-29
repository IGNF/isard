"""Elevation profile: the relief along a line, from Chamonix (1,035 m) up to the Aiguille du Midi (3,842 m), over the
IGN's orthophotos and relief. The line lies on the relief, its two ends are pins to drag; the relief is sampled along
it (`altitude_above_sea`, as fine as the relief tiles loaded there: sampled again when finer ones arrive), its length,
its lowest and highest points, what it climbs and descends printed. `show_at(fraction)` puts a dot on the map at that
point of the line, with its altitude."""

import itertools
import math

from isard_map import Map

# The line's ends at first: Chamonix's church and the Aiguille du Midi's summit
ends = [[6.8694, 45.9237], [6.8874, 45.8786]]
SAMPLES = 240
RADIUS = 6371008.8

m = Map(preset="ign-ortho-3d", center=(6.88, 45.899), zoom=12.9, pitch=58, bearing=-160)


def metres(a, b):
    """Metres between two points on the ground (haversine)"""
    (lon1, lat1), (lon2, lat2) = a, b
    h = (
        math.sin(math.radians(lat2 - lat1) / 2) ** 2
        + math.cos(math.radians(lat1)) * math.cos(math.radians(lat2)) * math.sin(math.radians(lon2 - lon1) / 2) ** 2
    )
    return 2 * RADIUS * math.asin(math.sqrt(h))


def collection(geometry=None):
    """A feature collection of one geometry, or none"""
    features = [{"type": "Feature", "properties": {}, "geometry": geometry}] if geometry else []
    return {"type": "FeatureCollection", "features": features}


def line_of(a, b):
    return collection({"type": "LineString", "coordinates": [a, b]})


line = m.add_lines(line_of(*ends), color="#ffcc33", width=4)
cursor = m.add_circles(collection(), color="#ffcc33", radius=7, stroke_color="#1d2433", stroke_width=2)

# The profile: (where, metres along the line, altitude above the sea), the points where the relief is loaded; the
# sampling under way
profile = []
sampling = {"round": 0, "at": [], "answers": {}}


def length_text(value):
    """Metres in words: 850 m, 4.2 km"""
    return f"{value / 1000:.1f} km" if value >= 1000 else f"{round(value)} m"


def summary():
    """The line's length, its lowest and highest points, what it climbs and descends, in words"""
    if not profile:
        return "Waiting for the relief…"
    elevations = [e for *_, e in profile]
    steps = [b - a for a, b in itertools.pairwise(elevations)]
    climb = sum(d for d in steps if d > 0)
    descent = -sum(d for d in steps if d < 0)
    return (
        f"{length_text(profile[-1][1])} · {round(min(elevations))} to {round(max(elevations))} m · "
        f"↗ {round(climb)} m · ↘ {round(descent)} m"
    )


def sampled(round_, i, elevation):
    """An answer of the relief: the profile made once all of this round's are there"""
    if round_ != sampling["round"]:
        return
    sampling["answers"][i] = elevation
    if len(sampling["answers"]) < SAMPLES:
        return
    length = metres(*ends)
    answers = sorted(sampling["answers"].items())
    profile[:] = [(sampling["at"][i], length * i / (SAMPLES - 1), e) for i, e in answers if e is not None]
    print(summary())


def draw(_event=None):
    """The relief sampled again along the line"""
    (a, b), steps = ends, [i / (SAMPLES - 1) for i in range(SAMPLES)]
    sampling["round"] += 1
    sampling["at"] = [[a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] for t in steps]
    sampling["answers"] = {}
    for i, lon_lat in enumerate(sampling["at"]):
        m.altitude_above_sea(lon_lat, then=lambda e, r=sampling["round"], i=i: sampled(r, i, e))


def show_at(fraction):
    """The point of the profile nearest to a fraction (0 to 1) of the line: a dot on the map, its altitude"""
    if not profile:
        return
    target = min(1, max(0, fraction)) * profile[-1][1]
    lon_lat, distance, elevation = min(profile, key=lambda p: abs(p[1] - target))
    m.set_data(cursor, collection({"type": "Point", "coordinates": lon_lat}))
    print(f"{length_text(distance)} along: {round(elevation)} m")


def moved(i, lon_lat, done):
    """An end dragged: the line follows it, the profile once it is dropped"""
    ends[i] = lon_lat
    m.set_data(line, line_of(*ends))
    if done:
        draw()


# The ends: pins to drag, the line and the profile following them
for i, at in enumerate(ends):
    pin = m.new("Marker", draggable=True).set_lon_lat(at).add_to(m)
    pin.on("drag", lambda event, i=i: moved(i, event["lonLat"], False))
    pin.on("dragend", lambda event, i=i: moved(i, event["lonLat"], True))

# Sampled again as finer relief loads (the map idles once it has)
m.on("idle", draw)
draw()
m
