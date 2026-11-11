"""A radar's coverage: from the Croix de Chamrousse (2253 m), where an aircraft flying at an altitude over the valley
of Grenoble is seen (green) and where the relief hides it (red), within 40 km (`set_viewshed` with `altitude`), on the
IGN relief; `cover` shows another altitude, an aircraft flying up the valley and back at it (a model on a path, above
the sea)."""

import itertools
import math

from isard_map import Map, prop

AIRCRAFT = "https://raw.githubusercontent.com/CesiumGS/cesium/main/Apps/SampleData/models/CesiumAir/Cesium_Air.glb"
SPEED = 300 / 3.6  # 300 km/h
# The circuit up the Grésivaudan, from Grenoble towards Pontcharra and back, its legs 700 m from its middle (under
# 1300 m of relief all along)
FROM, TO, HALF = (5.745, 45.205), (5.985, 45.395), 700
NORTH, EAST = 110_540, 111_320 * math.cos(math.radians(45.3))  # metres a degree, in the valley
LEG, TURN, SCALE = 24, 12, 120  # points of a leg, of a turn; the aircraft drawn 120 times its size


def circuit() -> list[tuple[float, float]]:
    """The circuit's points (metres east and north): a leg up on the south-east side, a turn, a leg down, a turn"""
    ax, ay = FROM[0] * EAST, FROM[1] * NORTH
    dx, dy = TO[0] * EAST - ax, TO[1] * NORTH - ay
    length = math.hypot(dx, dy)
    ux, uy = dx / length, dy / length
    px, py = uy, -ux  # the right of the way up
    ox, oy = ax + 300 * px, ay + 300 * py  # the middle, 300 m to that side along the valley's floor

    def leg(up: bool) -> list[tuple[float, float]]:
        side = HALF if up else -HALF
        ts = [i / LEG if up else 1 - i / LEG for i in range(LEG + 1)]
        return [(ox + dx * t + px * side, oy + dy * t + py * side) for t in ts]

    def turn(end: bool) -> list[tuple[float, float]]:
        cx, cy, sign = (ox + dx, oy + dy, 1) if end else (ox, oy, -1)
        angles = [math.pi * (k + 1) / TURN for k in range(TURN - 1)]
        return [
            (
                cx + sign * (px * HALF * math.cos(a) + ux * HALF * math.sin(a)),
                cy + sign * (py * HALF * math.cos(a) + uy * HALF * math.sin(a)),
            )
            for a in angles
        ]

    return leg(True) + turn(True) + leg(False) + turn(False) + leg(True)[:1]


POINTS = circuit()
ALONG = list(itertools.accumulate((math.dist(a, b) for a, b in itertools.pairwise(POINTS)), initial=0.0))
LAP = ALONG[-1] / SPEED * 1000  # a lap, ms of the map's clock


def flight(altitude):
    """The aircraft flying the circuit at `altitude` above the sea"""
    points = [[x / EAST, y / NORTH, altitude] for x, y in POINTS]
    return [{"path": {"points": points, "times": [d / SPEED * 1000 for d in ALONG]}, "scale": SCALE}]


m = Map(
    center=(5.889, 45.188),
    zoom=11,
    pitch=60,
    bearing=-10,
    basemap="ign-ortho",
    terrain={"model": "ign"},
    projection="mercator",
    time=0,
)
RADAR = (5.904, 45.1261)  # the Croix de Chamrousse (2253 m)
# The radar, marked and named on its summit
SITE = {
    "type": "FeatureCollection",
    "features": [
        {"type": "Feature", "properties": {"name": "Radar"}, "geometry": {"type": "Point", "coordinates": RADAR}}
    ],
}
m.js.add_circles(data=SITE, color="#fff", radius=6, stroke_color="#1f2933", stroke_width=2.5)
m.js.add_symbols(
    data=SITE,
    text=prop("name"),
    size=15,
    color="#1f2933",
    halo_color="#fff",
    halo_width=2,
    anchor="bottom",
    offset=[0, -0.8],
    overlap=True,
)
# Its propellers at their pace in the clock played 20 times as fast
aircraft = m.add_models(
    url=AIRCRAFT, instances=flight(2500), altitude_reference="sea", animation={"clock": True, "speed": 0.05}
)


def cover(altitude):
    """The radar's coverage at an altitude (metres), or "volume": the space it covers, green where it sees, red where the
    relief hides it (seen from farther out: m.ease_to(center=(5.86, 44.95), zoom=8.35, pitch=72, bearing=-10)); 15 m up
    on the summit, all round, 40 km"""
    m.set_viewshed(
        {
            "position": list(RADAR),
            "height": 15,
            "range": 40_000,
            **({"volume": True} if altitude == "volume" else {"altitude": altitude}),
            "visible_color": "#2f9e44",
            "hidden_color": "#e03131",
            "opacity": 0.6,
        }
    )
    aircraft.set_instances(flight(2500 if altitude == "volume" else altitude))


cover(2500)
m.play(range=[0, LAP], speed=20)
m
