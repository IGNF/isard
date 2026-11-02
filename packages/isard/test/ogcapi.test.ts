import { afterEach, describe, expect, test } from 'bun:test';
import { ogcFeatures, ogcMapTiles, ogcSource, ogcTiles } from '../src/data/ogcapi.ts';

const original = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = original;
});

/** A server answering each URL asked (its JSON by its path and query), the URLs kept in `asked` */
const serve = (answer: (url: URL) => unknown, asked: URL[] = []) => {
  globalThis.fetch = (async (input: URL | string) => {
    const url = new URL(input);

    asked.push(url);

    return Response.json(answer(url));
  }) as unknown as typeof fetch;

  return asked;
};

const feature = (id: number) => ({ type: 'Feature', id, properties: { n: id }, geometry: null });

describe('ogcFeatures', () => {
  test('the query asked: box, CQL2 filter, CRS, properties; the pages followed by their next links', async () => {
    const asked = serve((url) => {
      const page = Number(url.searchParams.get('page') ?? 0);

      return {
        type: 'FeatureCollection',
        features: [feature(2 * page), feature(2 * page + 1)],
        // Relative links, the last page without one
        links: page < 2 ? [{ rel: 'next', href: `items?f=json&limit=2&page=${page + 1}` }] : [],
      };
    });
    const collection = await ogcFeatures('https://example.org/ogc', 'castles', {
      bbox: [5, 51, 6, 52],
      filter: "region = 'Mosel'",
      crs: 'http://www.opengis.net/def/crs/EPSG/0/2154',
      properties: ['name'],
      pageSize: 2,
    });
    const first = asked[0];

    expect(first?.pathname).toBe('/ogc/collections/castles/items');
    expect(Object.fromEntries(first?.searchParams ?? [])).toEqual({
      f: 'json',
      limit: '2',
      bbox: '5,51,6,52',
      filter: "region = 'Mosel'",
      'filter-lang': 'cql2-text',
      crs: 'http://www.opengis.net/def/crs/EPSG/0/2154',
      properties: 'name',
    });
    // Spaces as %20: a + would come back as %2B in a server's next link
    expect(first?.search).toContain('filter=region%20%3D%20');
    expect(asked.map((url) => url.searchParams.get('page'))).toEqual([null, '1', '2']);
    expect(collection.features.map((f) => f.id)).toEqual([0, 1, 2, 3, 4, 5]);
    // The CRS named, as the WFS's: the feature layers reproject it
    expect(collection.crs).toEqual({
      type: 'name',
      properties: { name: 'http://www.opengis.net/def/crs/EPSG/0/2154' },
    });
  });

  test('at most `count` features; an empty page ends it; not a collection throws', async () => {
    serve(() => ({
      type: 'FeatureCollection',
      features: [feature(0), feature(1), feature(2)],
      links: [{ rel: 'next', href: 'items?next' }],
    }));
    expect((await ogcFeatures('https://example.org', 'c', { count: 5 })).features.length).toBe(5);

    const asked = serve(() => ({
      type: 'FeatureCollection',
      features: [],
      links: [{ rel: 'next', href: 'items?again' }],
    }));

    expect((await ogcFeatures('https://example.org', 'c')).features).toEqual([]);
    expect(asked.length).toBe(1);
    serve(() => ({ message: 'no' }));
    await expect(ogcFeatures('https://example.org', 'c')).rejects.toThrow('not a GeoJSON feature collection');
  });
});

describe('ogcTiles', () => {
  const vector = {
    dataType: 'vector',
    tileMatrixSetURI: 'http://www.opengis.net/def/tilematrixset/OGC/1.0/WebMercatorQuad',
    tileMatrixSetLimits: [{ tileMatrix: '5' }, { tileMatrix: '16' }],
    links: [
      {
        rel: 'item',
        type: 'application/vnd.mapbox-vector-tile',
        href: 'WebMercatorQuad/{tileMatrix}/{tileRow}/{tileCol}?f=mvt',
        templated: true,
      },
    ],
  };

  test("a tileset's template in {z}/{x}/{y}, its levels; a list of tilesets: its Web Mercator one", async () => {
    serve((url) =>
      url.pathname.endsWith('/tiles')
        ? {
            tilesets: [
              {
                tileMatrixSetURI: 'http://www.opengis.net/def/tilematrixset/OGC/1.0/WorldCRS84Quad',
                links: [{ rel: 'self', href: 'tiles/WorldCRS84Quad' }],
              },
              { tileMatrixSetURI: vector.tileMatrixSetURI, links: [{ rel: 'self', href: 'tiles/WebMercatorQuad' }] },
            ],
          }
        : vector,
    );

    expect(await ogcTiles('https://example.org/collections/c/tiles')).toEqual({
      url: 'https://example.org/collections/c/tiles/WebMercatorQuad/{z}/{y}/{x}?f=mvt',
      minZoom: 5,
      maxZoom: 16,
      dataType: 'vector',
    });
    expect(await ogcSource('https://example.org/collections/c/tiles')).toMatchObject({
      type: 'vector',
      minzoom: 5,
    });
    await expect(ogcMapTiles('https://example.org/collections/c/tiles')).rejects.toThrow("a style's source");
  });

  test("a map tileset: a raster layer's options; another grid than Web Mercator throws", async () => {
    serve(() => ({
      dataType: 'map',
      tileMatrixSetId: 'WebMercatorQuad',
      links: [
        { rel: 'item', type: 'image/png', href: 'https://tiles.example.org/{tileMatrix}/{tileRow}/{tileCol}.png' },
      ],
    }));
    expect(await ogcMapTiles('https://example.org/map/tiles/WebMercatorQuad', { opacity: 0.5 })).toEqual({
      url: 'https://tiles.example.org/{z}/{y}/{x}.png',
      minZoom: 0,
      maxZoom: 22,
      opacity: 0.5,
    });
    expect(await ogcSource('https://example.org/map/tiles/WebMercatorQuad')).toEqual({
      type: 'raster',
      tiles: ['https://tiles.example.org/{z}/{y}/{x}.png'],
      tileSize: 256,
      minzoom: 0,
      maxzoom: 22,
    });
    serve(() => ({ tileMatrixSetId: 'WorldCRS84Quad', links: [] }));
    await expect(ogcTiles('https://example.org/t')).rejects.toThrow('Web Mercator');
  });
});
