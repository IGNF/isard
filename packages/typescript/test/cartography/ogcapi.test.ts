import { afterEach, describe, expect, test } from 'bun:test';
import { ogcFeatures, ogcMapTiles, ogcSource, ogcTiles } from '../../src/cartography/ogcapi.ts';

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

  test("a map tileset: a raster layer's options", async () => {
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
  });

  test('another grid: its tile matrix set from its tiling-scheme link, the raster reprojected by the map', async () => {
    const tms = {
      id: 'WorldCRS84Quad',
      crs: 'http://www.opengis.net/def/crs/OGC/1.3/CRS84',
      tileMatrices: [
        { id: '0', cellSize: 0.703125, pointOfOrigin: [-180, 90], matrixWidth: 2, matrixHeight: 1 },
        { id: '1', cellSize: 0.3515625, pointOfOrigin: [-180, 90], matrixWidth: 4, matrixHeight: 2 },
      ],
    };
    const tileset = (id: string) => ({
      dataType: 'map',
      tileMatrixSetURI: `http://www.opengis.net/def/tilematrixset/OGC/1.0/${id}`,
      tileMatrixSetLimits: [{ tileMatrix: '1', minTileCol: 0, minTileRow: 0, maxTileCol: 3, maxTileRow: 1 }],
      links: [
        { rel: 'http://www.opengis.net/def/rel/ogc/1.0/tiling-scheme', href: `/tileMatrixSets/${id}` },
        { rel: 'item', type: 'image/png', href: `${id}/{tileMatrix}/{tileRow}/{tileCol}.png` },
      ],
    });
    const asked = serve((url) => {
      if (url.pathname.startsWith('/tileMatrixSets/')) return tms;
      if (url.pathname.endsWith('/tiles')) {
        return {
          tilesets: ['WorldCRS84Quad', 'EuropeanETRS89_LAEAQuad'].map((id) => ({
            tileMatrixSetURI: `http://www.opengis.net/def/tilematrixset/OGC/1.0/${id}`,
            links: [{ rel: 'self', href: `tiles/${id}` }],
          })),
        };
      }

      return tileset(url.pathname.split('/').at(-1) ?? '');
    });
    // No Web Mercator tileset: the first
    const options = await ogcMapTiles('https://example.org/c/map/tiles', { opacity: 0.5 });

    expect(options).toMatchObject({
      url: 'https://example.org/c/map/tiles/WorldCRS84Quad/{z}/{y}/{x}.png',
      opacity: 0.5,
      grid: { crs: tms.crs, name: 'WorldCRS84Quad', matrices: [{ id: '1', limits: [0, 0, 3, 1] }] },
    });
    expect(options.minZoom).toBeUndefined();
    expect(asked.map((u) => u.pathname)).toContain('/tileMatrixSets/WorldCRS84Quad');
    // The one asked for
    expect((await ogcTiles('https://example.org/c/map/tiles', { tileMatrixSet: 'EuropeanETRS89_LAEAQuad' })).url).toBe(
      'https://example.org/c/map/tiles/EuropeanETRS89_LAEAQuad/{z}/{y}/{x}.png',
    );
    // A map tileset is not a style's source there; a vector one is, redrawn by the workers, in a CRS built in only
    await expect(ogcSource('https://example.org/c/map/tiles')).rejects.toThrow("ogcMapTiles'");
    serve((url) =>
      url.pathname.startsWith('/tileMatrixSets/') ? tms : { ...tileset('WorldCRS84Quad'), dataType: 'vector' },
    );

    const source = await ogcSource('https://example.org/t/WorldCRS84Quad');
    const [tiles = ''] = source.tiles;

    expect(source).toMatchObject({ type: 'vector', minzoom: 0 });
    expect(tiles).toMatch(/^regrid:[^/]+\/\{z\}\/\{x\}\/\{y\}$/);
    expect(JSON.parse(decodeURIComponent(tiles.slice('regrid:'.length, -'/{z}/{x}/{y}'.length)))).toMatchObject({
      tiles: 'https://example.org/t/WorldCRS84Quad/{z}/{y}/{x}.png',
      grid: { crs: tms.crs, matrices: [{ id: '1' }] },
    });
    serve((url) =>
      url.pathname.startsWith('/tileMatrixSets/')
        ? { ...tms, crs: 'http://www.opengis.net/def/crs/EPSG/0/3035' }
        : { ...tileset('EuropeanETRS89_LAEAQuad'), dataType: 'vector' },
    );
    await expect(ogcSource('https://example.org/t/EuropeanETRS89_LAEAQuad')).rejects.toThrow('built into isard');
    // A grid without its definition
    serve(() => ({
      tileMatrixSetId: 'WorldCRS84Quad',
      links: [{ rel: 'item', href: '{tileMatrix}/{tileRow}/{tileCol}' }],
    }));
    await expect(ogcTiles('https://example.org/t')).rejects.toThrow('no link to its tile matrix set');
  });
});
