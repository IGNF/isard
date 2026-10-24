/**
 * Rising water, shared by the TypeScript and React examples: the IGN's terrain model (RGE ALTI) over central Paris as
 * a grid of altitudes, read once from the Géoplateforme's WMS (`image/x-bil;bits=32`: raw floats), a ground shader
 * that paints the water where a level stands over the ground, coloured by its depth, and the flooded area and the
 * depth at a place computed from the same grid.
 *
 * The water is one flat level (a "bathtub" model): the Seine's slope through Paris (a few decimetres) is left out, and
 * low ground behind the banks floods as soon as the level passes it, even where the river would not reach it.
 */
import type { LonLat } from 'isard';

/** The grid's area: central Paris, from the Pont du Garigliano to the Pont National (west, south, east, north) */
export const BOUNDS: [number, number, number, number] = [2.265, 48.825, 2.4, 48.875];
/** Points of the grid across (about 7 metres apart on the ground), and down as many as square cells take */
const COLUMNS = 1400;

/** The Seine's level at the Pont d'Austerlitz, as Paris reads it: metres on its scale, whose zero stands at 25.92 m
 * above the IGN's sea level (NGF-IGN69) */
export const SCALE_ZERO = 25.92;

/** Levels on the Austerlitz scale to try: the river's usual one, the floods of June 2016 and January 1910 */
export const LEVELS: { name: string; scale: number }[] = [
  { name: 'Usual', scale: 1.2 },
  { name: 'June 2016', scale: 6.1 },
  { name: 'January 1910', scale: 8.62 },
];

const RADIUS = 6378137;
const mercatorX = (lon: number) => ((lon * Math.PI) / 180) * RADIUS;
const mercatorY = (lat: number) => Math.log(Math.tan(Math.PI / 4 + (lat * Math.PI) / 360)) * RADIUS;

/** The terrain: altitudes (metres) row after row from the north, and how the grid lies on the map */
export interface Terrain {
  heights: Float32Array;
  columns: number;
  rows: number;
  /** Size of a cell in EPSG:3857 metres (what the shader's offsets are in), and on the ground */
  cell: number;
  groundCell: number;
}

/** The terrain of `BOUNDS`, read from the Géoplateforme */
export const loadTerrain = async (): Promise<Terrain> => {
  const [west, south, east, north] = BOUNDS;
  const box = [mercatorX(west), mercatorY(south), mercatorX(east), mercatorY(north)];
  const cell = (mercatorX(east) - mercatorX(west)) / COLUMNS;
  const rows = Math.round((mercatorY(north) - mercatorY(south)) / cell);
  const url =
    'https://data.geopf.fr/wms-r/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap' +
    '&LAYERS=ELEVATION.ELEVATIONGRIDCOVERAGE.HIGHRES&STYLES=&CRS=EPSG:3857' +
    `&BBOX=${box.join(',')}&WIDTH=${COLUMNS}&HEIGHT=${rows}&FORMAT=image/x-bil;bits=32`;
  const response = await fetch(url);

  if (!response.ok) throw new Error(`The terrain could not be read: ${response.status}`);

  const heights = new Float32Array(await response.arrayBuffer());
  // Web Mercator stretches the ground by 1 / cos(latitude)
  const groundCell = cell * Math.cos((((south + north) / 2) * Math.PI) / 180);

  return { heights, columns: COLUMNS, rows, cell, groundCell };
};

/** The ground shader: the water where the level stands over the ground (between the grid's points, linearly), light
 * where shallow, deep blue past 3 m, its shore drawn a pixel wide */
export const WATER_SHADER = `
  uniform highp sampler2D u_terrain;
  uniform float u_level;
  uniform float u_cell;
  uniform vec2 u_size;
  vec4 ground(vec2 offset) {
    // The grid's points are the centres of its cells: the ground between four of them, linearly
    vec2 at = offset * ISARD_CIRCUMFERENCE / u_cell - 0.5;
    if (any(lessThan(at, vec2(0.0))) || any(greaterThanEqual(at, u_size - 1.0))) return vec4(0.0);
    ivec2 i = ivec2(floor(at));
    vec2 f = fract(at);
    float h = mix(
      mix(texelFetch(u_terrain, i, 0).r, texelFetch(u_terrain, i + ivec2(1, 0), 0).r, f.x),
      mix(texelFetch(u_terrain, i + ivec2(0, 1), 0).r, texelFetch(u_terrain, i + ivec2(1, 1), 0).r, f.x),
      f.y
    );
    float depth = u_level - h;
    if (depth <= 0.0) return vec4(0.0);
    float t = clamp(depth / 3.0, 0.0, 1.0);
    vec3 water = mix(vec3(0.45, 0.75, 0.95), vec3(0.05, 0.25, 0.6), t);
    // The shore: darker within a pixel of no depth
    float shore = 1.0 - smoothstep(0.0, fwidth(depth) * 1.5, depth);
    float a = mix(0.55, 0.8, t);
    vec3 c = mix(water, vec3(0.02, 0.15, 0.4), shore * 0.8);
    return vec4(c * a, a);
  }`;

/** The ground layer's options for `map.addGround`, the level given in metres above sea level */
export const waterLayer = (terrain: Terrain, level: number) => ({
  anchor: [BOUNDS[0], BOUNDS[3]] as LonLat,
  bounds: BOUNDS,
  code: WATER_SHADER,
  textures: {
    u_terrain: { format: 'r32f' as const, width: terrain.columns, height: terrain.rows, data: terrain.heights },
  },
  uniforms: { u_level: level, u_cell: terrain.cell, u_size: [terrain.columns, terrain.rows] },
});

/** Square kilometres under water at a level */
export const floodedArea = (terrain: Terrain, level: number): number => {
  const wet = terrain.heights.reduce((n, h) => (h < level ? n + 1 : n), 0);

  return (wet * terrain.groundCell * terrain.groundCell) / 1e6;
};

/** The water's depth at a place (metres, 0 on dry ground), undefined off the grid */
export const depthAt = (terrain: Terrain, [lon, lat]: LonLat, level: number): number | undefined => {
  const [west, , , north] = BOUNDS;
  const column = Math.floor((mercatorX(lon) - mercatorX(west)) / terrain.cell);
  const row = Math.floor((mercatorY(north) - mercatorY(lat)) / terrain.cell);

  if (column < 0 || row < 0 || column >= terrain.columns || row >= terrain.rows) return undefined;

  return Math.max(0, level - (terrain.heights[row * terrain.columns + column] ?? level));
};

/** The depth at a place in words */
export const depthText = (depth: number | undefined): string => {
  if (depth === undefined) return '';

  return depth > 0 ? `Water ${depth.toFixed(1)} m deep here` : 'Dry ground here';
};
