/**
 * Records `tests/fixtures/ifc-place.json` and `tests/fixtures/ifc-model.json` from the TypeScript IFC reader that
 * `layers::city::ifc` replaced (`packages/typescript/src/city/ifc.ts` at commit 85887590): what places each model
 * (`placeIfc` on the placing its worker read: the example files' and a few written for it), each file's storeys,
 * elements and some elements' properties, and the storey meshes `storeyModel` made of a few parts. Run once against
 * that commit, with web-ifc 0.0.78's Node build (its `web-ifc-api-node.js` copied as `web-ifc-api.js`, beside `web-ifc-node.wasm`) and the IFC files of the `ifc`, `ifc-scene` and `section-box` examples
 * in a folder:
 *
 *   bun scripts/test/ifc-fixture.ts <web-ifc package folder> <folder of .ifc files>
 *
 * The Rust test (`crates/domain/layers/tests/ifc.rs`) reads both; the files it reads itself are those of
 * `crates/domain/layers/data/ifc/`. It also writes `crates/domain/layers/data/ifc/products.txt`, the classes of
 * products of each schema web-ifc knows and their attributes after the seven every product has, from the package's
 * `ifc-schema.d.ts` (copied beside it): how `layers::city::ifc` names an element's class and its attributes.
 */

import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [packageFolder, filesFolder] = process.argv.slice(2);

if (!packageFolder || !filesFolder) throw new Error('usage: bun scripts/test/ifc-fixture.ts <web-ifc> <ifc files>');

const root = resolve(import.meta.dir, '../..');
const source = readFileSync(join(root, 'packages/typescript/src/city/ifc.ts'), 'utf8');
const worker = source.slice(source.indexOf('const WORKER = `') + 16, source.indexOf('`;\n\n/** A part of the model'));
/** What each file's worker said places it, by the file it read last */
const placings: unknown[] = [];

/** A worker running the old worker's code in this thread: its messages answered as a Worker's */
class ThreadWorker {
  onmessage: ((event: { data: unknown }) => void) | undefined;
  onerror: ((event: { message: string }) => void) | undefined;
  private readonly handle: (event: { data: unknown }) => Promise<void>;

  constructor() {
    const post = (data: { type: string; place?: unknown }) => {
      if (data.type === 'model') placings.push(data.place);
      queueMicrotask(() => this.onmessage?.({ data }));
    };

    this.handle = new Function('postMessage', `let onmessage; ${worker}; return onmessage;`)(post);
  }

  postMessage(data: unknown) {
    void this.handle({ data });
  }

  terminate() {}
}

Object.assign(globalThis, { Worker: ThreadWorker });

// The old reader, gone since: this script runs from a checkout of 85887590 (`git worktree add --detach <dir> 85887590`,
// the script copied there)
const { loadIfc, placeIfc, storeyModel } = await import(join(root, 'packages/typescript/src/city/ifc.ts'));
const webIfc = `${resolve(packageFolder)}/`;
const files = readdirSync(filesFolder)
  .filter((name) => name.endsWith('.ifc'))
  .sort();
const models = [];
const placed = [];

/** A number kept to 9 significant digits: what the fixture compares */
const round = (value: unknown) => (typeof value === 'number' ? Number(value.toPrecision(9)) : value);

for (const file of files) {
  const bytes = readFileSync(join(filesFolder, file));
  const model = await loadIfc(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength), { webIfc });
  const asked = [0, 1, 2, Math.floor(model.elements.length / 2), model.elements.length - 1].filter(
    (k, i, all) => k >= 0 && k < model.elements.length && all.indexOf(k) === i,
  );
  const properties = [];

  for (const element of asked) properties.push({ element, properties: await model.properties(element) });
  models.push({
    file,
    storeys: model.storeys.map(
      ({ id, name, elevation, elements }: { id: number; name: string; elevation: number; elements: number[] }) => ({
        id,
        name,
        elevation: round(elevation),
        elements,
      }),
    ),
    elements: model.elements,
    properties,
  });
  placed.push({ name: file, placing: placings.at(-1), place: model.place ?? null });
  model.close();
}

/** Placings written for the cases the files do not have */
const written = [
  {
    name: 'a map conversion turned and scaled, in millimetres, shifted',
    placing: { shift: [12, 3, -40], unit: 0.001, map: [500000, 7000000, 12, 0.8, 0.6, 1.0004], crs: 'EPSG:32760' },
  },
  {
    name: 'a map conversion in Lambert-93 without a scale nor an axis',
    placing: { shift: [0, 0, 0], unit: 1, map: [652000, 6862000, 35, 1, 0, 1], crs: 'EPSG:2154' },
  },
  {
    name: "a map conversion in a CRS isard does not know: its site's place",
    placing: {
      shift: [-5, 1, 2],
      unit: 1,
      map: [1, 2, 3, 1, 0, 1],
      crs: 'EPSG:999999',
      site: [2.35, 48.85, 30],
      north: [0.5, 0.8660254],
    },
  },
  {
    name: 'a site turned by its true north, in feet',
    placing: { shift: [3, 0, -4], unit: 0.3048, site: [-87.6, 41.88, 180], north: [-0.6, 0.8] },
  },
  { name: 'a site without a true north', placing: { shift: [0, 0, 0], unit: 1, site: [8.4365, 49.1004, 110] } },
  { name: 'nothing that places it', placing: { shift: [1, 2, 3], unit: 1 } },
].map(({ name, placing }) => ({ name, placing, place: placeIfc(placing) ?? null }));

/** A triangle of element `feature` in `color` at height `y` */
const part = (feature: number, color: [number, number, number, number], y: number) => ({
  feature,
  color,
  positions: Float32Array.of(0, y, 0, 1, y, 0, 0, y, 1),
  indices: Uint32Array.of(0, 1, 2),
});
const parts = [
  part(0, [0.8, 0.8, 0.8, 1], 0),
  part(3, [0.2, 0.4, 0.9, 0.5], 1),
  part(5, [0.8, 0.8, 0.8, 1], 2),
  part(6, [0.80001, 0.8, 0.8, 1], 3),
];
const glb = storeyModel(parts);
const length = new DataView(glb.buffer).getUint32(12, true);
const gltf = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)));
const bin = 28 + length;
const values = (accessor: number): number[] => {
  const a = gltf.accessors[accessor];
  const view = gltf.bufferViews[a.bufferView];
  const size = a.type === 'VEC3' ? 3 : 1;
  const bytes = glb.buffer.slice(bin + view.byteOffset, bin + view.byteOffset + a.count * size * 4);

  return [...(a.componentType === 5125 ? new Uint32Array(bytes) : new Float32Array(bytes))].map(round) as number[];
};
const storey = {
  parts: parts.map(({ feature, color, positions, indices }) => ({
    feature,
    color,
    positions: [...positions],
    indices: [...indices],
  })),
  primitives: gltf.meshes[0].primitives.map(
    (p: { attributes: { POSITION: number; _BATCHID: number }; indices: number; material: number }) => ({
      color: gltf.materials[p.material].pbrMetallicRoughness.baseColorFactor,
      blend: gltf.materials[p.material].alphaMode === 'BLEND',
      positions: values(p.attributes.POSITION),
      features: values(p.attributes._BATCHID),
      indices: values(p.indices),
    }),
  ),
};
/** Why the headings are compared to a hundredth of a degree: the old reader took the grid's convergence from a point
 * 100 m north on a sphere, `isard-geodesy` gives it exactly (0.002 degree apart in UTM 60 south) */
const HEADING = 'convergence: the old reader measured it 100 m north on a sphere, isard-geodesy computes it';
const header = {
  recorded: 'scripts/test/ifc-fixture.ts from packages/typescript/src/city/ifc.ts at 85887590, web-ifc 0.0.78',
};

writeFileSync(
  join(root, 'tests/fixtures/ifc-place.json'),
  `${JSON.stringify({ ...header, tolerance: { degrees: 1e-9, metres: 1e-6, heading: 0.01, why: HEADING }, cases: [...placed, ...written] }, null, 1)}\n`,
);
writeFileSync(
  join(root, 'tests/fixtures/ifc-model.json'),
  `${JSON.stringify({ ...header, tolerance: { metres: 1e-6 }, models, storey }, null, 1)}\n`,
);

/** The attributes every product starts with */
const PRODUCT = ['GlobalId', 'OwnerHistory', 'Name', 'Description', 'ObjectType', 'ObjectPlacement', 'Representation'];
const schemaText = readFileSync(join(packageFolder, 'ifc-schema.d.ts'), 'utf8');
const products = ['# Written by scripts/test/ifc-fixture.ts from web-ifc 0.0.78 (ifc-schema.d.ts): not to edit'];

for (const [, schema = '', body = ''] of schemaText.matchAll(/export declare namespace (IFC\w+) \{([\s\S]*?)\n\}/g)) {
  products.push(`[${schema}]`);
  for (const [, name = '', fields = ''] of body.matchAll(
    /\n {4}class (Ifc\w+) extends \w+ \{\n([\s\S]*?)\n {8}constructor/g,
  )) {
    const names = [...fields.matchAll(/^ {8}(\w+): /gm)].map((m) => m[1]).filter((f) => f !== 'type');

    if (PRODUCT.every((p, i) => names[i] === p)) products.push([name, ...names.slice(7)].join(' '));
  }
}
writeFileSync(join(root, 'crates/domain/layers/data/ifc/products.txt'), `${products.join('\n')}\n`);
