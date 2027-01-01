import { afterAll, beforeAll, describe, expect, test } from 'bun:test';
import { archiveDescription, tileBytes } from '../../src/cartography/archives.ts';
import { setModules } from '../../src/decoding/task-modules.ts';
import { isCog } from '../../src/generated/map/module.ts';

/** A fixture of tests/fixtures (scripts/test/archives-fixture.ts) */
const fixture = async (name: string) => Bun.file(new URL(`../../../../tests/fixtures/${name}`, import.meta.url));

/** The files served by the fake `fetch`, by URL: the archives module the build made beside the vector tiles module's,
 * and the fixtures' files, answering range requests as a server does */
const served = new Map<string, Uint8Array<ArrayBuffer>>();
const realFetch = globalThis.fetch;

beforeAll(async () => {
  served.set(
    'https://t/isard_archives_bg.wasm',
    new Uint8Array(
      await Bun.file(new URL('../../src/generated/wasm/isard_archives_bg.wasm', import.meta.url)).arrayBuffer(),
    ),
  );
  setModules({ vectorTiles: 'https://t/isard_vector_tiles_bg.wasm' });
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = input instanceof Request ? input.url : String(input);
    const body = served.get(url);

    if (!body) return new Response(null, { status: 404 });

    const range = /bytes=(\d+)-(\d+)/.exec(new Headers(init?.headers).get('range') ?? '');

    if (!range) return new Response(body, { headers: { 'content-type': 'application/wasm' } });

    const [start, end] = [Number(range[1]), Math.min(Number(range[2]), body.length - 1)];

    return new Response(body.slice(start, end + 1), {
      status: 206,
      headers: { 'content-range': `bytes ${start}-${end}/${body.length}` },
    });
  }) as typeof fetch;
});
afterAll(() => {
  globalThis.fetch = realFetch;
  setModules({ vectorTiles: '' });
});

describe('archives', () => {
  test("a PMTiles archive's tiles and header read by the archives module as Protomaps' reader reads them", async () => {
    const { archives } = await (await fixture('pmtiles.json')).json();

    for (const { file, header, tiles } of archives) {
      const url = `https://t/${file}`;

      served.set(url, new Uint8Array(await (await fixture(file)).arrayBuffer()));
      const description = await archiveDescription(`pmtiles://${url}`);

      expect([description.minZoom, description.maxZoom]).toEqual([header.minZoom, header.maxZoom]);
      expect(description.bounds).toEqual(header.bounds);
      for (const { z, x, y, bytes } of tiles) {
        const read = await tileBytes(`pmtiles://${url}/${z}/${x}/${y}`);

        expect(read && Buffer.from(read).toString('base64')).toEqual(bytes ?? undefined);
      }
    }
  });

  test("an MBTiles file's tiles and metadata read by the archives module as SQLite answers", async () => {
    const { files } = await (await fixture('mbtiles.json')).json();

    for (const { file, metadata, tiles } of files) {
      const url = `https://t/${file}`;

      served.set(url, new Uint8Array(await (await fixture(file)).arrayBuffer()));
      expect((await archiveDescription(`mbtiles://${url}`)).metadata).toEqual(metadata);
      for (const { z, x, y, bytes } of tiles) {
        const read = await tileBytes(`mbtiles://${url}/${z}/${x}/${y}`);

        expect(read && Buffer.from(read).toString('base64')).toEqual(bytes ?? undefined);
      }
    }
  });
});

test('a GeoTIFF by its URL is a COG; a template of tiles that are GeoTIFFs is not', () => {
  expect(isCog('https://t/ortho.tif')).toBe(true);
  expect(isCog('https://t/ortho.tiff?v=2')).toBe(true);
  expect(isCog('https://t/{z}/{x}/{y}.tif')).toBe(false);
});
