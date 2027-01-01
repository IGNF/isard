/** GeoPackages opened by the page, read by the archives module from the file of `tests/fixtures/geopackage-features.json`
 * as SQLite answers (the reader itself: `crates/domain/layers/tests/archives.rs`) */
import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { cogTile } from '../../src/cartography/archives.ts';
import { geoPackageGrid, openGeoPackage } from '../../src/cartography/geopackage.ts';
import { setModules } from '../../src/decoding/task-modules.ts';
import { inverseMany } from '../../src/generated/geodesy/geodesy.ts';

const fixtures = new URL('../../../../tests/fixtures/', import.meta.url);
const file = 'https://t/features.gpkg';
const elevations = 'https://t/elevations-integer.gpkg';
const realFetch = globalThis.fetch;
/** The requests of the file, by their range */
const asked: (string | null)[] = [];

beforeAll(async () => {
  const bytesOf = async (url: URL) => new Uint8Array(await Bun.file(url).arrayBuffer());
  const wasm = await bytesOf(new URL('../../src/generated/wasm/isard_archives_bg.wasm', import.meta.url));
  const files = new Map([
    [file, await bytesOf(new URL('archives/features.gpkg', fixtures))],
    [elevations, await bytesOf(new URL('archives/elevations-integer.gpkg', fixtures))],
  ]);

  setModules({ vectorTiles: 'https://t/isard_vector_tiles_bg.wasm' });
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = input instanceof Request ? input.url : String(input);

    if (url.endsWith('.wasm')) return new Response(wasm, { headers: { 'content-type': 'application/wasm' } });

    const geoPackage = files.get(url);

    if (!geoPackage) return new Response(null, { status: 404 });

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

  test('its elevations: their grid in the CRS of the file, their tiles the altitudes GDAL gives', async () => {
    const { tile: side, step, files } = await Bun.file(new URL('geopackage-elevations.json', fixtures)).json();
    const [{ extent, tiles }] = files;
    const grid = await geoPackageGrid().open(elevations);

    expect([...grid.extent]).toEqual(extent);
    expect([...grid.ids].sort()).toEqual(['0', '1']);

    // The north-west corner, from Lambert-93 to longitudes and latitudes and back
    const corner = new Float64Array([extent[0], extent[3]]);

    grid.inverse(corner);
    expect(corner[0]).toBeWithin(5, 7);
    grid.forward(corner);
    expect(corner[0]).toBeCloseTo(extent[0], 3);

    const [{ tile, altitudes }] = tiles;
    const url = `gpkg-elevations://${elevations}/${tile.join('/')}`;
    const read = await cogTile(url, 'auto', new AbortController().signal, 'values');

    if (!read || !('values' in read)) throw new Error('no values');
    expect([read.width, read.height]).toEqual([side, side]);
    altitudes.forEach((expected: number | null, i: number) => {
      const across = Math.ceil(side / step);
      const altitude = read.values[Math.floor(i / across) * step * side + (i % across) * step] ?? 0;

      if (expected === null) expect(altitude).toBeNaN();
      else expect(altitude).toBeCloseTo(expected, 2);
    });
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
