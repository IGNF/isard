/**
 * The geoid grids of `crates/domain/geodesy/src/geoid.rs` made again from PROJ's data: each IGN grid (`fr_ign_*.tif`, Licence
 * Ouverte) read node by node through PROJ's `cct` (its vertical grid shift), the nodes without a value (Réunion's sea)
 * filled from their neighbours, every `every`-th node kept (the grid first padded with its edge to a whole number of
 * them), in centimetres, northern row first, into `crates/domain/geodesy/data/geoid/<name>.bin`: each node as its difference from
 * the plane of its west, north and north-west neighbours (from its west one on the first row, its north one in the
 * first column), zigzagged and written in 7-bit groups (LEB128): a smooth surface's differences are small, most of
 * them a byte, and compress well (the 40 KB of the heights as `i16` are 25 KB gzipped, their differences 13 KB).
 *
 * The grids are those of the manifest, `crates/domain/geodesy/data/geoid/grids.json`: each its `name`, `territory`,
 * `proj` grid, `datum`, the vertical CRS of its altitudes in the EPSG registry (`verticalCode`, `verticalName`),
 * `every` (one node in so many kept) and `layer` (base or island) written by hand; this script writes the rest, its
 * nodes' geometry (`columns`, `rows`, `west`, `north`, `stepLon`, `stepLat`) and `within`, how far the kept nodes,
 * interpolated, are from every node of the full grid. The crate reads the manifest when it is built: a grid added or
 * replaced is an entry there, this script, then a reference point in `tests/fixtures/geoid.json` (`isard proj-check
 * --write`), no code.
 *
 *   bun scripts/dev/geoid.ts                        the PROJ data of `PROJ_DATA`, else Homebrew's
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const out = join(root, 'crates/domain/geodesy/data/geoid');
const projData = process.env.PROJ_DATA ?? '/opt/homebrew/share/proj';

/** A grid of the manifest, as written by hand (the step kept of each: the fewest nodes within about 0.1 m of the full
 * grid, RAF20's 0.33 m) */
interface Entry {
  name: string;
  territory: string;
  proj: string;
  datum: string;
  verticalCode: number;
  verticalName: string;
  every: number;
  layer: 'base' | 'island';
}

const manifestFile = join(out, 'grids.json');
const manifest = JSON.parse(readFileSync(manifestFile, 'utf8')) as {
  about: string;
  margin: number;
  fade: number;
  islandEdge: number;
  grids: Entry[];
};

/** The value at an index, which the code knows is there */
const at = <T>(values: ArrayLike<T>, i: number): T => {
  const value = values[i];

  if (value === undefined) {
    throw new Error(`no value at ${i}`);
  }

  return value;
};

type Geometry = { columns: number; rows: number; west: number; north: number; stepLon: number; stepLat: number };

/** The nodes' geometry from the GeoTIFF's tags (classic TIFF): size, pixel scale, tie point, pixel is area or point */
const geometry = (bytes: Uint8Array): Geometry => {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const little = view.getUint16(0) === 0x4949;
  const ifd = view.getUint32(4, little);
  const count = view.getUint16(ifd, little);
  const tag = (id: number) => {
    const entries = Array.from({ length: count }, (_, i) => ifd + 2 + i * 12);
    const entry = entries.find((at) => view.getUint16(at, little) === id);

    if (entry === undefined) {
      throw new Error(`tag ${id} missing`);
    }

    const type = view.getUint16(entry + 2, little);
    const n = view.getUint32(entry + 4, little);
    // SHORT, LONG and DOUBLE: the types of the tags read here
    const types: Record<number, [number, (p: number) => number]> = {
      3: [2, (p) => view.getUint16(p, little)],
      4: [4, (p) => view.getUint32(p, little)],
      12: [8, (p) => view.getFloat64(p, little)],
    };
    const known = types[type];

    if (known === undefined) {
      throw new Error(`tag ${id}: type ${type}`);
    }

    const [size, read] = known;
    const at = size * n > 4 ? view.getUint32(entry + 8, little) : entry + 8;

    return Array.from({ length: n }, (_, i) => read(at + i * size));
  };
  const scale = tag(33550);
  const [scaleX, scaleY] = [at(scale, 0), at(scale, 1)];
  const tie = tag(33922);
  const keys = tag(34735);
  // GTRasterTypeGeoKey (1025): 1 the tie point at a pixel's corner, 2 at its center (the node)
  const rasterType = Array.from({ length: at(keys, 3) }, (_, i) => keys.slice(4 + i * 4, 8 + i * 4)).find(
    (key) => key[0] === 1025,
  )?.[3];
  const half = rasterType === 2 ? 0 : 0.5;

  return {
    columns: at(tag(256), 0),
    rows: at(tag(257), 0),
    west: at(tie, 3) + half * scaleX,
    north: at(tie, 4) - half * scaleY,
    stepLon: scaleX,
    stepLat: scaleY,
  };
};

/** Every node's geoid height (m) through `cct`, NaN where the grid has none; rows north first */
const nodes = (file: string, g: Geometry): Float64Array => {
  const points = Array.from({ length: g.columns * g.rows }, (_, i) => {
    const [column, row] = [i % g.columns, Math.floor(i / g.columns)];
    // A nanodegree inside: PROJ refuses the outer nodes by a rounding error
    const lon = Math.min(
      Math.max(g.west + column * g.stepLon, g.west + 1e-9),
      g.west + (g.columns - 1) * g.stepLon - 1e-9,
    );
    const lat = Math.min(
      Math.max(g.north - row * g.stepLat, g.north - (g.rows - 1) * g.stepLat + 1e-9),
      g.north - 1e-9,
    );

    return `${lon.toFixed(10)} ${lat.toFixed(10)} 0`;
  });
  const run = Bun.spawnSync(['cct', '-d', '6', '+proj=vgridshift', `+grids=${file}`, '+multiplier=1'], {
    stdin: new TextEncoder().encode(`${points.join('\n')}\n`),
    env: { ...process.env, PROJ_DATA: projData },
  });

  if (!run.success) {
    throw new Error(`cct: ${run.stderr.toString()}`);
  }

  // A node without value: a '# Record … ERROR' line, then its reason in parentheses
  const values = run.stdout
    .toString()
    .trim()
    .split('\n')
    .filter((line) => !line.startsWith(' ('))
    .map((line) => (line.startsWith('#') ? Number.NaN : Number(line.trim().split(/\s+/)[2])));

  if (values.length !== points.length) {
    throw new Error(`${file}: ${values.length} values for ${points.length} nodes`);
  }

  return Float64Array.from(values);
};

/** The nodes without a value set to the mean of their neighbours that have one, ring after ring */
const filled = (values: Float64Array, columns: number, rows: number): Float64Array => {
  const v = Float64Array.from(values);

  while (v.some(Number.isNaN)) {
    const before = Float64Array.from(v);

    v.forEach((value, i) => {
      if (!Number.isNaN(value)) {
        return;
      }

      const [c, r] = [i % columns, Math.floor(i / columns)];
      const near = (
        [
          [c - 1, r],
          [c + 1, r],
          [c, r - 1],
          [c, r + 1],
        ] as const
      )
        .filter(([x, y]) => x >= 0 && x < columns && y >= 0 && y < rows)
        .map(([x, y]) => at(before, y * columns + x))
        .filter((n) => !Number.isNaN(n));

      v[i] = near.length > 0 ? near.reduce((a, b) => a + b, 0) / near.length : Number.NaN;
    });
  }

  return v;
};

mkdirSync(out, { recursive: true });

const grids = manifest.grids.map((entry) => {
  const { name, territory, proj: file, datum, verticalCode, verticalName, every, layer } = entry;
  const g = geometry(readFileSync(join(projData, file)));
  const full = nodes(file, g);
  const v = filled(full, g.columns, g.rows);
  const [columns, rows] = [Math.ceil((g.columns - 1) / every) + 1, Math.ceil((g.rows - 1) / every) + 1];
  // Every `every`-th node, past the last one the edge's value (the grid padded with its edge)
  const kept = Int16Array.from({ length: columns * rows }, (_, i) => {
    const [c, r] = [
      Math.min((i % columns) * every, g.columns - 1),
      Math.min(Math.floor(i / columns) * every, g.rows - 1),
    ];

    return Math.round(at(v, r * g.columns + c) * 100);
  });
  const node = (c: number, r: number) => at(kept, r * columns + c) / 100;
  // Bilinear, as `geoid.rs`, at each node of the full grid that has a value
  const error = Array.from(full).reduce((worst, value, i) => {
    if (Number.isNaN(value)) {
      return worst;
    }

    const [x, y] = [(i % g.columns) / every, Math.floor(i / g.columns) / every];
    const [c, r] = [Math.min(Math.floor(x), columns - 2), Math.min(Math.floor(y), rows - 2)];
    const [tx, ty] = [x - c, y - r];
    const top = node(c, r) * (1 - tx) + node(c + 1, r) * tx;
    const bottom = node(c, r + 1) * (1 - tx) + node(c + 1, r + 1) * tx;

    return Math.max(worst, Math.abs(top * (1 - ty) + bottom * ty - value));
  }, 0);
  // A step that is a fraction of a degree kept as one (every × 1/30°, not 0.0333333333333 × every)
  const step = (s: number) => {
    const n = Math.round(1 / s);

    return Math.abs(1 / s - n) < 1e-6 ? every / n : +(s * every).toFixed(9);
  };

  const cm = (c: number, r: number) => (c < 0 || r < 0 ? 0 : at(kept, r * columns + c));
  const bytes = Array.from(kept).flatMap((height, i) => {
    const [c, r] = [i % columns, Math.floor(i / columns)];
    // The prediction `geoid.rs` adds the difference to
    const predicted = c === 0 || r === 0 ? cm(c - 1, r) + cm(c, r - 1) : cm(c - 1, r) + cm(c, r - 1) - cm(c - 1, r - 1);
    const difference = height - predicted;
    // Zigzag: 0, -1, 1, -2… to 0, 1, 2, 3…; then 7 bits a byte, the high bit set on all but the last
    const zigzag = difference < 0 ? -2 * difference - 1 : 2 * difference;
    const groups = Array.from(
      { length: Math.max(1, Math.ceil(Math.log2(zigzag + 1) / 7)) },
      (_, k) => (zigzag >> (7 * k)) & 127,
    );

    return groups.map((group, k) => (k < groups.length - 1 ? group | 128 : group));
  });

  writeFileSync(join(out, `${name}.bin`), Uint8Array.from(bytes));
  console.log(
    `${name.padEnd(26)} ${columns}x${rows} (${file}, every ${every} of ${g.columns}x${g.rows}): within ${error.toFixed(3)} m`,
  );

  return {
    name,
    territory,
    proj: file,
    datum,
    verticalCode,
    verticalName,
    every,
    layer,
    // The error rounded up to the millimetre
    within: Math.max(0.001, Math.ceil(error * 1000) / 1000),
    columns,
    rows,
    west: +g.west.toFixed(9),
    north: +g.north.toFixed(9),
    stepLon: step(g.stepLon),
    stepLat: step(g.stepLat),
  };
});

writeFileSync(manifestFile, `${JSON.stringify({ ...manifest, grids }, null, 2)}\n`);
console.log(`${manifestFile} written: \`cargo test -p isard-geodesy\`, then \`isard proj-check\``);
