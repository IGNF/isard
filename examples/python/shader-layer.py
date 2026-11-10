"""A shader layer: the page's geometry drawn with its own WGSL among the layers (`add_shader_layer`), on WebGPU and on
the WebGL2 fallback alike. One hexagonal prism instanced at 576 columns over the centre of Paris (its corners a vertex,
the columns' centres and heights an instance), lit and colored in the shader, casting its shadows in the sun; the
column under the cursor picked and lit."""

import math

from isard_map import Map

ANCHOR = (2.3488, 48.8534)
RADIUS = 42
SIDE = 24

CODE = """
struct Out {
  @builtin(position) position: vec4f,
  @location(0) normal: vec3f,
  @location(1) height: f32,
  @location(2) @interpolate(flat) column: u32,
}

@vertex
fn vertex(v: Vertex) -> Out {
  var out: Out;

  out.position = isard_clip(vec3f(v.corner.xy * u.radius + v.offset, v.corner.z * v.height));
  out.normal = v.normal;
  out.height = v.height;
  out.column = v.instance_index;

  return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4f {
  let t = clamp(in.height / u.tallest, 0.0, 1.0);
  let lit = i32(in.column) == u.hovered;
  let color = select(mix(vec3f(0.16, 0.36, 0.62), vec3f(0.98, 0.6, 0.2), t), vec3f(1.0, 0.95, 0.55), lit);
  let light = 0.55 + 0.45 * max(dot(normalize(in.normal), normalize(vec3f(-0.4, -0.6, 0.7))), 0.0);

  return isard_color(vec4f(color * light, 1.0), in.column);
}
"""

# The hexagon's corners, unit radius, counter-clockwise from the east
HEXAGON = [(math.cos(i * math.pi / 3), math.sin(i * math.pi / 3)) for i in range(6)]

# The prism's triangles, unit radius and height: its top, then its sides, each corner with its face's normal
corners, normals = [], []
for i in range(6):
    (ax, ay), (bx, by) = HEXAGON[i], HEXAGON[(i + 1) % 6]
    side = (math.cos((i + 0.5) * math.pi / 3), math.sin((i + 0.5) * math.pi / 3), 0)
    corners += [0, 0, 1, ax, ay, 1, bx, by, 1]
    normals += [0, 0, 1] * 3
    corners += [ax, ay, 0, bx, by, 0, bx, by, 1, ax, ay, 0, bx, by, 1, ax, ay, 1]
    normals += list(side) * 6

# The columns on a hexagonal grid (metres east and north of the anchor), their heights a hill of waves
dx, dy = math.sqrt(3) * RADIUS * 1.08, 1.5 * RADIUS * 1.08
offsets, heights = [], []
for row in range(-SIDE // 2, SIDE // 2):
    for column in range(-SIDE // 2, SIDE // 2):
        x, y = (column + (0 if row % 2 == 0 else 0.5)) * dx, row * dy
        hill = math.exp(-(x * x + y * y) / (520 * 520))
        offsets += [x, y]
        heights.append(12 + 200 * hill * (0.65 + 0.35 * math.cos(x / 140) * math.sin(y / 170)))

m = Map(
    center=(2.3488, 48.853),
    zoom=14.7,
    pitch=55,
    bearing=25,
    projection="mercator",
    basemap="ign-plan",
    sun={"azimuth": 220, "altitude": 30},
)

columns = m.add_shader_layer(
    code=CODE,
    anchor=ANCHOR,
    attributes={
        "corner": {"data": corners, "size": 3},
        "normal": {"data": normals, "size": 3},
        "offset": {"data": offsets, "size": 2, "instanced": True},
        "height": {"data": heights, "size": 1, "instanced": True},
    },
    blend="opaque",
    cull=True,
    pickable=True,
    uniforms={"radius": RADIUS, "tallest": 212, "hovered": {"type": "i32", "value": -1}},
)

# The column under the cursor, lit: its instance, the feature the shader gives the picking
m.on("hoverfeature", lambda event: columns.set_uniform("hovered", event["hit"]["index"] if event["hit"] else -1))
m
