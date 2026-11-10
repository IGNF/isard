/**
 * The shader layer of the example: hexagonal columns over the centre of Paris, their heights a field the page
 * computes, drawn by the page's WGSL (one prism instanced at every column, lit, colored by its height), solid (their
 * shadows in the sun) and picked (the column under the pointer lit)
 */
import type { LonLat, ShaderLayerOptions } from 'isard';

/** The columns' centre: the Île de la Cité */
export const ANCHOR: LonLat = [2.3488, 48.8534];

/** Tilted over the columns, the sun low in the south-west */
export const CAMERA = { center: [2.3488, 48.853] as LonLat, zoom: 14.7, pitch: 55, bearing: 25 };
export const SUN = { azimuth: 220, altitude: 30 };

/** A column's radius and the columns along a side of the grid */
const RADIUS = 42;
const SIDE = 24;

/** The page's WGSL: the prism's corner scaled and moved to its column, lit by a light of its own, picked as its
 * column */
export const CODE = `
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
`;

/** The hexagon's corners, unit radius, counter-clockwise from the east */
const HEXAGON = Array.from({ length: 6 }, (_, i) => [Math.cos((i * Math.PI) / 3), Math.sin((i * Math.PI) / 3)]);

/** A triangle's three corners and its normal */
type Triangle = [number[][], number[]];

/** The prism's triangles, unit radius and height: its top, then its sides (no bottom), each with its normal */
const prism = (): { corners: number[]; normals: number[] } => {
  const at = (i: number): number[] => HEXAGON[i % 6] ?? [0, 0];
  const top: Triangle[] = HEXAGON.map((_, i) => [
    [
      [0, 0, 1],
      [...at(i), 1],
      [...at(i + 1), 1],
    ],
    [0, 0, 1],
  ]);
  const sides: Triangle[] = HEXAGON.flatMap((_, i) => {
    const [a, b] = [at(i), at(i + 1)];
    const normal = [Math.cos(((i + 0.5) * Math.PI) / 3), Math.sin(((i + 0.5) * Math.PI) / 3), 0];

    return [
      [
        [
          [...a, 0],
          [...b, 0],
          [...b, 1],
        ],
        normal,
      ],
      [
        [
          [...a, 0],
          [...b, 1],
          [...a, 1],
        ],
        normal,
      ],
    ] satisfies Triangle[];
  });
  const triangles = [...top, ...sides];

  return {
    corners: triangles.flatMap(([corners]) => corners.flat()),
    normals: triangles.flatMap(([, normal]) => [normal, normal, normal].flat()),
  };
};

/** The columns: their centres (metres east and north of the anchor) on a hexagonal grid, and their heights, a hill
 * of waves highest at the anchor */
const columns = (): { offsets: number[]; heights: number[] } => {
  const [dx, dy] = [Math.sqrt(3) * RADIUS * 1.08, 1.5 * RADIUS * 1.08];
  const cells = Array.from({ length: SIDE * SIDE }, (_, i) => {
    const [row, column] = [Math.floor(i / SIDE) - SIDE / 2, (i % SIDE) - SIDE / 2];

    return [(column + (row % 2 === 0 ? 0 : 0.5)) * dx, row * dy];
  });

  return {
    offsets: cells.flat(),
    heights: cells.map(([x = 0, y = 0]) => {
      const hill = Math.exp(-((x * x + y * y) / (520 * 520)));

      return 12 + 200 * hill * (0.65 + 0.35 * Math.cos(x / 140) * Math.sin(y / 170));
    }),
  };
};

/** The layer's options: the prism a vertex, the columns an instance */
export const shaderLayer = (): ShaderLayerOptions => {
  const { corners, normals } = prism();
  const { offsets, heights } = columns();

  return {
    code: CODE,
    anchor: ANCHOR,
    attributes: {
      corner: { data: corners, size: 3 },
      normal: { data: normals, size: 3 },
      offset: { data: offsets, size: 2, instanced: true },
      height: { data: heights, size: 1, instanced: true },
    },
    blend: 'opaque',
    cull: true,
    pickable: true,
    uniforms: { radius: RADIUS, tallest: 212, hovered: { type: 'i32', value: -1 } },
  };
};
