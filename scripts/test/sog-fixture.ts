/**
 * Writes the SOG contract test's fixtures: small files of Gaussian splats in `tests/fixtures/sog/`, and in
 * `tests/fixtures/sog.json` what PlayCanvas's engine reads from each. Never edited by hand: run this again when a case
 * changes.
 *
 * The files are written by `splat-transform` (PlayCanvas's converter) and read by `GSplatSogData`, the engine's reader.
 * Both are installed for this script only, in a folder of their own:
 *
 *   npm install --ignore-scripts @playcanvas/splat-transform@3.13.1 playcanvas@2.25.0
 *   bun scripts/test/sog-fixture.ts <that folder>
 *
 * The Rust test (`crates/technique/graphic-engine/tests/sog.rs`) reads them. `null-codebook.sog` stands for the files of
 * older converters, whose codebooks started with a null.
 */

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { $ } from 'bun';

const [installFolder] = process.argv.slice(2);

if (!installFolder) throw new Error('usage: bun scripts/test/sog-fixture.ts <folder of the two packages>');

const packages = resolve(installFolder, 'node_modules');
const converter = await import(join(packages, '@playcanvas/splat-transform/dist/index.mjs'));
const engine = await import(join(packages, 'playcanvas/build/playcanvas.mjs'));
const versionOf = (name: string): string =>
  JSON.parse(readFileSync(join(packages, name, 'package.json'), 'utf8')).version;

const fixtures = resolve(import.meta.dir, '../../tests/fixtures');
const files = join(fixtures, 'sog');

/** The splats written, a column a property of a trained scene's PLY: log scales, opacities before the sigmoid. The
 * rotations have each component as the largest in turn, a negative w, and none (the identity) */
const COLUMNS: Record<string, number[]> = {
  x: [-7, -4, -1, 2, 5, 8],
  y: [0, 1, 4, 9, 16, 25],
  z: [0, -0.5, -1, -1.5, -2, -2.5],
  rot_0: [1, 0.1, -0.5, 0.3, -0.9, 0.2],
  rot_1: [0, 0.9, 0.5, 0.2, 0.1, 0.3],
  rot_2: [0, 0.3, 0.6, -0.2, 0.2, -0.9],
  rot_3: [0, 0.2, 0.1, 0.9, -0.3, 0.1],
  scale_0: [-5, -4, -3, -2, -1, 0],
  scale_1: [-3, -2.7, -2.4, -2.1, -1.8, -1.5],
  scale_2: [-2, -2, -2, -2, -2, -2],
  f_dc_0: [-1, -0.7, -0.3, 0, 0.3, 0.7],
  f_dc_1: [1, 0.75, 0.5, 0.25, 0, -0.25],
  f_dc_2: [0, 0.1, 0.2, 0.3, 0.4, 0.5],
};
/** Opacities, 0 to 1; above 1, a splat merged from several, as only version 3 stores them */
const OPACITIES = [0.01, 0.1, 0.5, 0.8, 1, 1];
const MERGED_OPACITIES = [0.01, 0.1, 0.5, 0.8, 1, 1.4];

/** A SOG file as `splat-transform` writes it */
const write = async (version: 2 | 3, opacities: number[]): Promise<Uint8Array> => {
  const columns = Object.entries({ ...COLUMNS, opacity_linear: opacities }).map(
    ([name, values]) => new converter.Column(name, Float32Array.from(values)),
  );
  const pool = new converter.MemoryFileSystem();

  await converter.writeSog(
    {
      filename: 'scene.sog',
      bundle: true,
      iterations: 1,
      version,
      dataTable: new converter.DataTable(columns),
      logging: 'silent',
    },
    pool,
  );

  return pool.results.get('scene.sog');
};

/** The zip `file` with its entries deflated, and its `meta.json` changed by `edit` */
const rezip = async (
  file: Uint8Array,
  level: number,
  // biome-ignore lint/suspicious/noExplicitAny: the metadata is the converter's
  edit: (meta: any) => void = () => {},
): Promise<Uint8Array> => {
  const folder = mkdtempSync(join(tmpdir(), 'sog-'));

  writeFileSync(join(folder, 'in.sog'), file);
  await $`unzip -q in.sog -d scene && rm in.sog`.cwd(folder).quiet();

  const path = join(folder, 'scene/meta.json');
  const meta = JSON.parse(readFileSync(path, 'utf8'));

  edit(meta);
  writeFileSync(path, JSON.stringify(meta));
  await $`zip -q -X -${level} ../out.sog meta.json means_l.webp means_u.webp quats.webp scales.webp sh0.webp`
    .cwd(join(folder, 'scene'))
    .quiet();

  const out = readFileSync(join(folder, 'out.sog'));

  rmSync(folder, { recursive: true });

  return out;
};

/** The splats PlayCanvas's reader gives: its CPU iterator, on the images decoded by `splat-transform`'s codec */
const read = async (file: Uint8Array) => {
  const folder = mkdtempSync(join(tmpdir(), 'sog-'));

  writeFileSync(join(folder, 'in.sog'), file);
  await $`unzip -q in.sog`.cwd(folder).quiet();

  const codec = await converter.WebPCodec.create();
  const image = (name: string) => ({ _levels: [codec.decodeRGBA(readFileSync(join(folder, name))).rgba] });
  const data = new engine.GSplatSogData();

  data.meta = JSON.parse(readFileSync(join(folder, 'meta.json'), 'utf8'));
  data.means_l = image('means_l.webp');
  data.means_u = image('means_u.webp');
  data.quats = image('quats.webp');
  data.scales = image('scales.webp');
  data.sh0 = image('sh0.webp');
  data._patchCodebooks();
  rmSync(folder, { recursive: true });

  const center = new engine.Vec3();
  const rotation = new engine.Quat();
  const scale = new engine.Vec3();
  const color = new engine.Vec4();
  const splats = data.createIter(center, rotation, scale, color);

  return Array.from({ length: data.meta.count }, (_, index) => {
    splats.read(index);

    return {
      center: [center.x, center.y, center.z],
      rotation: [rotation.x, rotation.y, rotation.z, rotation.w],
      logScale: [scale.x, scale.y, scale.z],
      color: [color.x, color.y, color.z],
      opacity: color.w,
    };
  });
};

const second = await write(2, OPACITIES);
const cases: Record<string, Uint8Array> = {
  'version-2': second,
  'version-3': await write(3, MERGED_OPACITIES),
  deflated: await rezip(second, 9),
  'null-codebook': await rezip(second, 0, (meta) => {
    meta.scales.codebook[0] = null;
    meta.sh0.codebook[0] = null;
  }),
};

mkdirSync(files, { recursive: true });

const expected = [];

for (const [name, file] of Object.entries(cases)) {
  writeFileSync(join(files, `${name}.sog`), file);
  expected.push({ file: `${name}.sog`, splats: await read(file) });
}

const fixture = {
  reference: `playcanvas ${versionOf('playcanvas')}, @playcanvas/splat-transform ${versionOf('@playcanvas/splat-transform')}`,
  // isard computes in f32
  tolerance: 1e-5,
  cases: expected,
};

writeFileSync(join(fixtures, 'sog.json'), `${JSON.stringify(fixture)}\n`);
await $`bunx biome format --write ${join(fixtures, 'sog.json')}`.quiet();
