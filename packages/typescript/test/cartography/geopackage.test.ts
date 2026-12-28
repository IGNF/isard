/** GeoPackages opened by the page, read by the archives module from the file of `tests/fixtures/geopackage-features.json`
 * as SQLite answers (the reader itself: `crates/domain/layers/tests/archives.rs`) */
import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { openGeoPackage } from '../../src/cartography/geopackage.ts';
import { setModules } from '../../src/decoding/task-modules.ts';
import { inverseMany } from '../../src/geodesy/geodesy.api.ts';

const fixtures = new URL('../../../../tests/fixtures/', import.meta.url);
const file = 'https://t/features.gpkg';
const realFetch = globalThis.fetch;
/** The requests of the file, by their range */
const asked: (string | null)[] = [];

beforeAll(async () => {
  const bytesOf = async (url: URL) => new Uint8Array(await Bun.file(url).arrayBuffer());
  const wasm = await bytesOf(new URL('../../src/wasm/isard_archives_bg.wasm', import.meta.url));
  const geoPackage = await bytesOf(new URL('archives/features.gpkg', fixtures));

  setModules({ vectorTiles: 'https://t/isard_vector_tiles_bg.wasm' });
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = input instanceof Request ? input.url : String(input);

    if (url.endsWith('.wasm')) return new Response(wasm, { headers: { 'content-type': 'application/wasm' } });
    if (url !== file) return new Response(null, { status: 404 });

    const header = new Headers(input instanceof Request ? input.headers : init?.headers).get('range');
    const [, start, end] = /bytes=(\d+)-(\d+)/.exec(header ?? '') ?? [];

    asked.push(header);

    return new Response(geoPackage.slice(Number(start), Number(end) + 1), { status: 206 });
  }) as typeof fetch;
});
afterAll(() => {
  globalThis.fetch = realFetch;
  setModules({ vectorTiles: '' });
});

describe('GeoPackage', () => {
  test('its contents, NaN for a table without a CRS', async () => {
    const contents = await openGeoPackage(file).contents();

    expect(contents).toEqual([
      { table: 'sites', dataType: 'features', identifier: 'Sites', description: 'Some sites', srsId: 2154 },
      { table: 'notes', dataType: 'attributes', identifier: 'Notes', description: '', srsId: Number.NaN },
    ]);
    expect(asked.every((range) => range !== null)).toBe(true);
  });

  test('a CRS by its id, an error for one it does not have', async () => {
    expect(await openGeoPackage(file).crs(2154)).toBe('EPSG:2154');
    await expect(openGeoPackage(file).crs(27572)).rejects.toThrow('isard: GeoPackage SRS 27572: not in the file');
  });

  test('a feature table as GeoJSON in longitudes and latitudes, its other columns its properties', async () => {
    const { tables } = await Bun.file(new URL('geopackage-features.json', fixtures)).json();
    const [sites, notes] = tables;
    const read = await openGeoPackage(file).features('sites');

    expect(read.features.map((f) => f.properties)).toEqual(
      sites.features.map((f: { properties: object }) => f.properties),
    );
    expect(read.features.map((f) => f.geometry?.type)).toEqual(
      sites.features.map((f: { geometry: { type: string } | null }) => f.geometry?.type),
    );

    const [point] = read.features;
    const [x, y, z] = sites.features[0].geometry.coordinates;
    const lonLat = new Float64Array([x, y]);

    inverseMany('EPSG:2154', lonLat);
    expect(point?.geometry).toEqual({ type: 'Point', coordinates: [lonLat[0] ?? 0, lonLat[1] ?? 0, z] });
    // A table without a geometry nor a CRS
    expect((await openGeoPackage(file).features('notes')).features).toEqual(notes.features);
  });

  test('a table the file does not have is an error', async () => {
    await expect(openGeoPackage(file).features('roads')).rejects.toThrow('no table roads');
  });
});
