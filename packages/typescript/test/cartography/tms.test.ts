import { describe, expect, test } from 'bun:test';
import { planTile, resolveGrid } from '../../src/cartography/grid.ts';
import { parseTileMatrixSet } from '../../src/cartography/tms.ts';

/** The first two matrices of OGC's WorldCRS84Quad, as a server serves them (17-083r4, annex D) */
const WORLD_CRS84_QUAD = {
  id: 'WorldCRS84Quad',
  uri: 'http://www.opengis.net/def/tilematrixset/OGC/1.0/WorldCRS84Quad',
  crs: 'http://www.opengis.net/def/crs/OGC/1.3/CRS84',
  orderedAxes: ['Lon', 'Lat'],
  tileMatrices: [0, 1].map((z) => ({
    id: String(z),
    cellSize: 0.703125 / 2 ** z,
    cornerOfOrigin: 'topLeft',
    pointOfOrigin: [-180, 90],
    matrixWidth: 2 ** (z + 1),
    matrixHeight: 2 ** z,
    tileWidth: 256,
    tileHeight: 256,
  })),
};

describe('parseTileMatrixSet', () => {
  test("WorldCRS84Quad: its CRS, its matrices, a tileset's limits; planned as the map's tiles", () => {
    const grid = parseTileMatrixSet(WORLD_CRS84_QUAD, [
      { tileMatrix: '1', minTileCol: 0, minTileRow: 0, maxTileCol: 3, maxTileRow: 1 },
    ]);

    expect(grid.crs).toBe('http://www.opengis.net/def/crs/OGC/1.3/CRS84');
    expect(grid.name).toBe('WorldCRS84Quad');
    // The tileset has only matrix 1
    expect(grid.matrices).toEqual([
      {
        id: '1',
        resolution: 0.3515625,
        origin: [-180, 90],
        tileWidth: 256,
        tileHeight: 256,
        matrixWidth: 4,
        matrixHeight: 2,
        limits: [0, 0, 3, 1],
      },
    ]);
    // The map's tile 1/1/0 (north-east quarter of Web Mercator): from the matrix's two north-east tiles
    const job = planTile(resolveGrid(grid), '{z}/{y}/{x}', 1, 1, 0, 256);

    expect(job?.sources.map((s) => s.url)).toEqual(['1/0/2', '1/0/3']);
  });

  test('latitude first (EPSG:4326 listed so, or by default): the origin turned into x, y', () => {
    const lat = { ...WORLD_CRS84_QUAD, crs: 'http://www.opengis.net/def/crs/EPSG/0/4326', orderedAxes: ['Lat', 'Lon'] };
    const swapped = (tms: unknown) =>
      parseTileMatrixSet({
        ...(tms as object),
        tileMatrices: WORLD_CRS84_QUAD.tileMatrices.map((m) => ({ ...m, pointOfOrigin: [90, -180] })),
      }).matrices?.[0]?.origin;

    expect(swapped(lat)).toEqual([-180, 90]);
    expect(swapped({ ...lat, orderedAxes: undefined })).toEqual([-180, 90]);
    // A CRS object naming its URI
    expect(parseTileMatrixSet({ ...WORLD_CRS84_QUAD, crs: { uri: 'EPSG:2154' } }).crs).toBe('EPSG:2154');
  });

  test("what the map's grids cannot place throws: an origin at the bottom left, rows of coalesced tiles", () => {
    const first = WORLD_CRS84_QUAD.tileMatrices[0];

    expect(() =>
      parseTileMatrixSet({ ...WORLD_CRS84_QUAD, tileMatrices: [{ ...first, cornerOfOrigin: 'bottomLeft' }] }),
    ).toThrow('top left');
    expect(() =>
      parseTileMatrixSet({
        ...WORLD_CRS84_QUAD,
        tileMatrices: [{ ...first, variableMatrixWidths: [{ coalesce: 2, minTileRow: 0, maxTileRow: 0 }] }],
      }),
    ).toThrow('coalesced');
    expect(() => parseTileMatrixSet({ id: 'x', tileMatrices: [] })).toThrow('no CRS');
    expect(() => parseTileMatrixSet('nothing')).toThrow('not a tile matrix set');
  });
});
