import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { decode, decodedBytes } from '../../src/data/mvt.ts';
import { bytes, command, string, tile, uint, varint, zigzag } from '../../src/data/mvt-writer.ts';
import initVectorTiles from '../../src/wasm/isard_vector_tiles.js';
import { type LayerSummary, summary } from './mvt-fingerprint.ts';

// The reader, in the vector tiles module (built by `bun run build`)
await initVectorTiles({
  module_or_path: readFileSync(join(import.meta.dir, '../../src/wasm/isard_vector_tiles_bg.wasm')),
});

/** The contract's fixture (`tests/fixtures/mvt.json`, made by `scripts/test/mvt-fixture.ts` from the reference) */
interface Fixture {
  reference: string;
  tiles: { name: string; file: string; layers: LayerSummary[] }[];
  cases: { name: string; bytes: number[]; layers: LayerSummary[] }[];
  malformed: { name: string; bytes: number[] }[];
}

const root = join(import.meta.dir, '../../../..');
const fixture = JSON.parse(readFileSync(join(root, 'tests/fixtures/mvt.json'), 'utf8')) as Fixture;
const fileBytes = (file: string): Uint8Array => {
  const raw = readFileSync(join(root, file));

  return new Uint8Array(file.endsWith('.gz') ? gunzipSync(raw) : raw);
};
/** The summaries of a tile as isard reads it, without the ids (the SDK's features do not give them) */
const read = (data: Uint8Array) =>
  [...decode(data)].map(([name, layer]) => {
    const { ids: _, ...rest } = summary(name, layer.extent, layer.features);

    return rest;
  });
const expected = (layers: LayerSummary[]) => layers.map(({ ids: _, ...rest }) => rest);

describe(`mvt: the contract with the reference (tests/fixtures/mvt.json, ${fixture.reference})`, () => {
  test.each(fixture.tiles.map((t) => [t.name, t] as const))('%s', (_, t) => {
    expect(read(fileBytes(t.file))).toEqual(expected(t.layers));
  });
  test.each(fixture.cases.map((c) => [c.name, c] as const))('%s', (_, c) => {
    expect(read(Uint8Array.from(c.bytes))).toEqual(expected(c.layers));
  });
  // None of it read: the former reader (TypeScript) read what it could of them
  test.each(fixture.malformed.map((c) => [c.name, c] as const))('malformed, an error: %s', (_, c) => {
    expect(() => decode(Uint8Array.from(c.bytes))).toThrow(/mvt:/);
  });
});

describe('mvt: the columns seen from TypeScript', () => {
  test("a layer's point lists: views of one buffer, made as they are read; the tile's heap weighed", () => {
    const point = (x: number, y: number) => [
      ...uint(3, 1),
      ...bytes(4, [...command(1, 1), ...varint(zigzag(x)), ...varint(zigzag(y))]),
    ];
    const bytesOf = tile([...string(1, 'poi'), ...bytes(2, point(1, 2)), ...bytes(2, point(3, 4))]);
    const decoded = decode(bytesOf);
    const [a, b] = decoded.get('poi')?.features ?? [];
    const [ra, rb] = [a?.geometry[0], b?.geometry[0]];

    expect([ra, rb].map((r) => Array.from(r ?? []))).toEqual([
      [1, 2],
      [3, 4],
    ]);
    expect(ra instanceof Int32Array && rb instanceof Int32Array && ra.buffer === rb.buffer).toBe(true);
    // A new view each read, of the same values
    expect(a?.geometry[0]).not.toBe(ra);
    expect(decodedBytes(decoded)).toBeGreaterThan(0);
  });

  test("a feature's properties: an object made as they are read, the same through the task, again after it", async () => {
    const keys = ['class', 'name'].flatMap((k) => string(3, k));
    const values = [string(1, 'shop'), string(1, 'Bazar')].flatMap((v) => bytes(4, v));
    const tags = [0, 0, 1, 1].flatMap((i) => varint(i));
    const feature = [...bytes(2, tags), ...uint(3, 1)];
    const decoded = decode(tile([...string(1, 'poi'), ...keys, ...values, ...bytes(2, feature)]));
    const f = decoded.get('poi')?.features[0];
    const first = f?.properties;

    expect(first).toEqual({ class: 'shop', name: 'Bazar' });
    expect(f?.properties).toBe(first);
    await new Promise((resolve) => setTimeout(resolve));
    expect(f?.properties).not.toBe(first);
    expect(f?.properties).toEqual({ class: 'shop', name: 'Bazar' });
  });
});
