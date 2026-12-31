/** The Géoplateforme's styles: LiDAR HD's footprints */
import { describe, expect, test } from 'bun:test';
import {
  geoplateformeWms,
  geoplateformeWmts,
  IGN_ATTRIBUTION,
  LIDAR_HD_FOOTPRINTS,
} from '../../src/cartography/geoplateforme.ts';
import { isStyle } from '../../src/style/style.ts';

describe('LIDAR_HD_FOOTPRINTS', () => {
  test('a style for each vector tiles of LiDAR HD: one vector source each, its layers on it', () => {
    Object.values(LIDAR_HD_FOOTPRINTS).forEach((style) => {
      const sources = Object.entries(style.sources);

      expect(isStyle(style)).toBe(true);
      // A style's tiles come from its first vector source: one only
      expect(sources).toHaveLength(1);
      expect(style.layers.every((layer) => layer.source === sources[0]?.[0])).toBe(true);
    });
    expect(LIDAR_HD_FOOTPRINTS.blocks.sources.blocks?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-chantier');
    expect(LIDAR_HD_FOOTPRINTS.tiles.sources.tiles?.tiles?.[0]).toContain('IGNF_NUAGES-DE-POINTS-LIDAR-HD-produit');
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
    // Where the WMTS's Lambert-93 sets lie
    const { bounds } = geoplateformeWmts('X', { matrixSet: '2154_10cm_6_20' }).grid as { bounds: number[] };

    expect(options.grid).toMatchObject({ crs: 'EPSG:2154', bounds });
    expect(bounds).toHaveLength(4);
    expect(geoplateformeWms('X', { crs: 'EPSG:4326' }).url).toContain('CRS=CRS:84');
    expect(geoplateformeWms('X').url).toContain('CRS=EPSG:3857&BBOX={bbox}&WIDTH=256&HEIGHT=256');
  });

  test('an option given as undefined is left out: the IGN stays credited', () => {
    expect(geoplateformeWms('X', { attribution: undefined } as object).attribution).toBe(IGN_ATTRIBUTION);
    expect(geoplateformeWmts('X', { attribution: undefined } as object).attribution).toBe(IGN_ATTRIBUTION);
  });
});
