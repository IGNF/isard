import { describe, expect, test } from 'bun:test';
import { geoplateformeWms, geoplateformeWmts } from '../../src/cartography/geoplateforme.ts';
import { gridZooms, resolveGrid } from '../../src/cartography/grid.ts';
import { geoplateformeGrid } from '../../src/map/module.api.ts';

// The plans of a grid's tiles are the engine's (`isard_layers::xyz::reprojection`, tested against the recorded plans in
// `crates/domain/layers/tests/reprojection_plans.rs`)
describe('the zooms a grid spans', () => {
  test('its finest level, its coarsest two zooms out; every zoom without matrices', () => {
    // The Géoplateforme's Lambert-93 pyramid (2154_10cm_6_20)
    const lambert93 = resolveGrid(geoplateformeGrid('2154_10cm_6_20') ?? { crs: 'EPSG:2154' });

    expect(gridZooms(lambert93)).toEqual({ minZoom: 3, maxZoom: 19 });
    expect(gridZooms(resolveGrid({ crs: 'EPSG:2154' }))).toEqual({ minZoom: 0, maxZoom: 19 });
  });
});

describe("the Géoplateforme's Lambert-93 layers", () => {
  test('a WMTS layer in a Lambert-93 matrix set: its grid, the set in the URL', () => {
    const options = geoplateformeWmts('GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2.L93', {
      matrixSet: '2154_10cm_6_20',
      format: 'image/jpeg',
    });

    expect(options.url).toContain('TILEMATRIXSET=2154_10cm_6_20&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}');
    expect(options.maxZoom).toBeUndefined();

    const grid = options.grid as { matrices: { id: string; resolution: number }[]; crs: string };

    expect(grid.crs).toBe('EPSG:2154');
    expect(grid.matrices[0]).toMatchObject({ id: '6', resolution: 3276.8 });
    expect(grid.matrices.at(-1)).toMatchObject({ id: '20', resolution: 0.2 });
    // A set it cannot make: wmtsGrid says
    expect(() => geoplateformeWmts('INRAE_CARTE-SOLS', { matrixSet: '2154_10m_0_14' })).toThrow('wmtsGrid');
    expect(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS')).toMatchObject({ maxZoom: 19 });
  });

  test('a WMS asked for in Lambert-93, or in CRS:84 for EPSG:4326', () => {
    const options = geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS', { crs: 'EPSG:2154' });

    expect(options.url).toContain('CRS=EPSG:2154&BBOX={bbox}&WIDTH={width}&HEIGHT={height}');
    expect(options.grid).toMatchObject({ crs: 'EPSG:2154', bounds: [-5.5, 41, 10, 51.5] });
    expect(geoplateformeWms('X', { crs: 'EPSG:4326' }).url).toContain('CRS=CRS:84');
    expect(geoplateformeWms('X').url).toContain('CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256');
  });
});
