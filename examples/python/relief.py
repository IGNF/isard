"""Relief and a ground shader: the IGN terrain model (RGE ALTI) and PLAN.IGN with its hillshade under the Mont Blanc,
from the Géoplateforme, a sky and fog, and a fragment shader run over the ground itself (rings every 500 m around the
cursor), so that it lies on the mountains exactly as the basemap does. The shader gets the Mercator offset of each
pixel from its anchor, exact at any zoom."""

import math

from isard_map import Map

MONT_BLANC = (6.8652, 45.8326)

m = Map(
    center=(6.92, 45.87),
    zoom=12.2,
    pitch=68,
    bearing=-140,
    max_pitch=80,
    basemap="ign-plan",
    hillshade=0.5,
    terrain={"model": "ign", "exaggeration": 1.5},
    atmosphere={},
    projection="mercator",
)

rings = m.add_ground(
    anchor=MONT_BLANC,
    code="""
    fn ground(offset: vec2f) -> vec4f {
      // Mercator metres from the cursor, then ground metres (Web Mercator stretches by 1 / cos(latitude))
      let d = length((offset - u.cursor) * ISARD_CIRCUMFERENCE) * u.metres;
      // Distance to the nearest ring, metres; lines two pixels wide whatever the zoom (fwidth: metres per pixel)
      let w = fwidth(d);
      let ring = abs(fract(d / 500.0 + 0.5) - 0.5) * 500.0;
      let line = 1.0 - smoothstep(w, 2.0 * w, ring);
      let fade = max(1.0 - d / 3000.0, 0.0);
      let a = max(line * 0.95, 0.18) * fade;
      return vec4f(vec3f(0.95, 0.35, 0.15) * a, a);
    }""",
    uniforms={"cursor": [0, 0], "metres": math.cos(math.radians(MONT_BLANC[1]))},
)


def mercator(lon, lat):
    """Web Mercator, from 0 to 1"""
    return (lon + 180) / 360, 0.5 - math.log(math.tan(math.pi / 4 + math.radians(lat) / 2)) / (2 * math.pi)


AX, AY = mercator(*MONT_BLANC)


def follow(hover):
    """The rings around the cursor: its Mercator offset from the anchor"""
    if hover["lonLat"]:
        x, y = mercator(*hover["lonLat"])
        rings.set_uniform("cursor", [x - AX, y - AY])


m.on("hover", follow)
m
