"""Rising water: the Seine rising through Paris, its water painted over the ground by a ground shader from the IGN's
terrain model (RGE ALTI, read once in the page as a grid of altitudes) wherever a level stands over it, coloured by its
depth, the BD TOPO buildings standing in it. The level is set on the Austerlitz scale, as Paris reads the Seine: the
flood of June 2016 at first. A click tells the water's depth there. The level is flat (a "bathtub" model)."""

import math

from isard_map import Map, js, ref

# The grid's area: central Paris, from the Pont du Garigliano to the Pont National (west, south, east, north)
WEST, SOUTH, EAST, NORTH = 2.265, 48.825, 2.4, 48.875
# Points of the grid across (about 7 metres apart on the ground), and down as many as square cells take
COLUMNS = 1400
# The zero of the Austerlitz scale, metres above the IGN's sea level (NGF-IGN69)
SCALE_ZERO = 25.92
# Levels on the scale: the river's usual one, the floods of June 2016 and January 1910
LEVELS = {"Usual": 1.2, "June 2016": 6.1, "January 1910": 8.62}

RADIUS = 6378137


def mercator_x(lon):
    return math.radians(lon) * RADIUS


def mercator_y(lat):
    return math.log(math.tan(math.pi / 4 + math.radians(lat) / 2)) * RADIUS


# The grid in EPSG:3857: its box, the size of a cell (what the shader's offsets are in), its rows
BOX = [mercator_x(WEST), mercator_y(SOUTH), mercator_x(EAST), mercator_y(NORTH)]
CELL = (BOX[2] - BOX[0]) / COLUMNS
ROWS = round((BOX[3] - BOX[1]) / CELL)
TERRAIN_URL = (
    "https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap"
    "&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857"
    f"&BBOX={','.join(map(str, BOX))}&WIDTH={COLUMNS}&HEIGHT={ROWS}&FORMAT=image/x-bil;bits=32"
)

# The water where the level stands over the ground (between the grid's points, linearly), light where shallow, deep
# blue past 3 m, its shore drawn a pixel wide
WATER_SHADER = """
  fn ground(offset: vec2f) -> vec4f {
    // The grid's points are the centres of its cells: the ground between four of them, linearly
    let at = offset * ISARD_CIRCUMFERENCE / u.cell - 0.5;
    let i = clamp(vec2i(floor(at)), vec2i(0), vec2i(u.size) - 2);
    let f = fract(at);
    let h = mix(
      mix(textureLoad(terrain, i, 0).r, textureLoad(terrain, i + vec2i(1, 0), 0).r, f.x),
      mix(textureLoad(terrain, i + vec2i(0, 1), 0).r, textureLoad(terrain, i + vec2i(1, 1), 0).r, f.x),
      f.y,
    );
    let depth = u.level - h;
    // The shore: darker within a pixel of no depth (the derivative before any branch)
    let shore = 1.0 - smoothstep(0.0, fwidth(depth) * 1.5, depth);
    if (any(at < vec2f(0.0)) || any(at >= u.size - 1.0) || depth <= 0.0) {
      return vec4f(0.0);
    }
    let t = clamp(depth / 3.0, 0.0, 1.0);
    let water = mix(vec3f(0.45, 0.75, 0.95), vec3f(0.05, 0.25, 0.6), t);
    let a = mix(0.55, 0.8, t);
    let c = mix(water, vec3f(0.02, 0.15, 0.4), shore * 0.8);
    return vec4f(c * a, a);
  }"""

level = SCALE_ZERO + LEVELS["June 2016"]

m = Map(
    center=(2.3467, 48.8545),
    zoom=15.2,
    pitch=55,
    bearing=-25,
    basemap="ign-plan-grey-vector",
    terrain={"model": "ign"},
)
# The BD TOPO buildings (bati_surf, which the style draws flat) raised to their height; their surfaces
# without a height (cemeteries, sports grounds) left out
m.vector_tiles(style=ref("PLAN_STYLES.grey")).vectors(
    layers=js("() => false"),
    extra_layers=[
        {
            "id": "buildings",
            "type": "fill-extrusion",
            "source-layer": "bati_surf",
            "filter": [">", ["coalesce", ["get", "hauteur"], 0], 0],
            "paint": {"fill-extrusion-color": "#e4e1d8", "fill-extrusion-height": ["get", "hauteur"]},
        }
    ],
)

# The terrain read in the page (raw floats, row after row from the north) as the shader's texture; the uniforms' names
# as WGSL reads them (`u.level`, not camelized)
water = m.add_ground(
    anchor=[WEST, NORTH],
    bounds=[WEST, SOUTH, EAST, NORTH],
    code=WATER_SHADER,
    textures=js(
        f"fetch('{TERRAIN_URL}').then((r) => r.arrayBuffer()).then((b) => ({{"
        f"terrain: {{ format: 'r32f', width: {COLUMNS}, height: {ROWS}, data: new Float32Array(b) }} }}))"
    ),
    uniforms=js(f"({{ level: {level}, cell: {CELL}, size: [{COLUMNS}, {ROWS}] }})"),
)
print(f"The Seine at {level - SCALE_ZERO:.2f} m on the Austerlitz scale ({level:.2f} m NGF)")

# Another level: water.set_uniform("level", SCALE_ZERO + LEVELS["January 1910"])


def tell(ground):
    """The water's depth over the ground's altitude, both above the sea (NGF-IGN69), in words"""
    if ground is not None:
        print(f"Water {level - ground:.1f} m deep here" if ground < level else "Dry ground here")


def depth(click):
    """The water's depth at a click, from the relief the map holds there"""
    if click.get("lonLat"):
        m.altitude_above_sea(click["lonLat"], then=tell)


m.on("click", depth)
m
