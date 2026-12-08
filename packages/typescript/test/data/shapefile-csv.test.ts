import { describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import { parseCsv, parseWktGeometry } from '../../src/data/csv.ts';
import type { Position } from '../../src/data/features.ts';
import { loadShapefile, parseShapefile } from '../../src/data/shapefile.ts';
import { unzip } from '../../src/data/zip.ts';
import { getCrs } from '../../src/geodesy/geodesy.api.ts';
import { crsOfWkt } from '../../src/geodesy/wkt.ts';

const fixture = (name: string) => Bun.file(join(import.meta.dir, 'fixtures/shapefile', name));

/** The first position of a feature's geometry */
const first = (geometry: unknown): Position | undefined => {
  let c: unknown = geometry && typeof geometry === 'object' && 'coordinates' in geometry ? geometry.coordinates : [];

  while (Array.isArray(c) && Array.isArray(c[0])) c = c[0];

  return Array.isArray(c) ? (c as Position) : undefined;
};

/** A `.shp` of polygons from rings (x, y), each ring one part: its header and one record */
const shp = (rings: number[][][]): ArrayBuffer => {
  const points = rings.flat();
  const content = 44 + 4 * rings.length + 16 * points.length;
  const view = new DataView(new ArrayBuffer(100 + 8 + content));

  view.setInt32(0, 9994, false);
  view.setInt32(24, (100 + 8 + content) / 2, false);
  view.setInt32(28, 1000, true);
  view.setInt32(32, 5, true);
  view.setInt32(100, 1, false);
  view.setInt32(104, content / 2, false);
  view.setInt32(108, 5, true);
  view.setInt32(144, rings.length, true);
  view.setInt32(148, points.length, true);
  rings.reduce((start, ring, i) => {
    view.setInt32(152 + 4 * i, start, true);

    return start + ring.length;
  }, 0);
  points.forEach(([x = 0, y = 0], i) => {
    const at = 152 + 4 * rings.length + 16 * i;

    view.setFloat64(at, x, true);
    view.setFloat64(at + 8, y, true);
  });

  return view.buffer;
};

describe('Shapefile', () => {
  test("the BD TOPO's buildings (Géoplateforme WFS, a zip): Lambert-93 to longitudes and latitudes, Latin-1 attributes, no Z dropped", async () => {
    const buildings = await loadShapefile(fixture('bdtopo-batiment.zip'));
    const building = buildings.features[0];

    expect(buildings.features).toHaveLength(40);
    expect(building?.geometry?.type).toBe('Polygon');
    expect(first(building?.geometry)).toEqual([expect.closeTo(2.4212, 4), expect.closeTo(48.8444, 4)]);
    // Read in the encoding its .cst names, the IGN's "Pas de Z" (-1000 m) dropped, dates and logicals read
    expect(building?.properties).toMatchObject({
      nature: 'Indifférenciée',
      constructi: true,
      date_creat: '2014-05-19',
      methode_d0: 'Pas de Z',
    });
  });

  test("the communes of ADMIN EXPRESS in EPSG:4326 written latitude first, as their .prj's axes say", async () => {
    const communes = await loadShapefile(fixture('admin-express-commune.zip'));

    expect(communes.features.map((f) => f.properties.nom_offici)).toContain('Fontenay-sous-Bois');
    expect(first(communes.features[0]?.geometry)).toEqual([expect.closeTo(2.4563, 4), expect.closeTo(48.8465, 4)]);
    // A commune's code keeps its leading zero (a character field)
    expect(communes.features[0]?.properties.code_insee).toBe('94033');
  });

  test('rings: an outer one clockwise with its hole, a second outer one: a MultiPolygon wound as GeoJSON', () => {
    const outer = [
      [0, 0],
      [0, 10],
      [10, 10],
      [10, 0],
      [0, 0],
    ];
    const hole = [
      [2, 2],
      [4, 2],
      [4, 4],
      [2, 4],
      [2, 2],
    ];
    const other = [
      [20, 0],
      [20, 5],
      [25, 5],
      [25, 0],
      [20, 0],
    ];
    const { features } = parseShapefile({ shp: shp([outer, hole, other]) });
    const geometry = features[0]?.geometry;

    expect(geometry?.type).toBe('MultiPolygon');
    if (geometry?.type !== 'MultiPolygon') return;
    expect(geometry.coordinates.map((p) => p.length)).toEqual([2, 1]);
    // Outer rings counter-clockwise, holes clockwise (RFC 7946)
    expect(geometry.coordinates[0]?.[0]?.[1]).toEqual([10, 0]);
    expect(geometry.coordinates[0]?.[1]?.[1]).toEqual([2, 4]);
  });

  test('not a Shapefile; a .prj it cannot place', () => {
    expect(() => parseShapefile({ shp: new ArrayBuffer(120) })).toThrow('not a Shapefile');
    expect(() =>
      parseShapefile({
        shp: shp([]),
        prj: 'PROJCS["NTF_Paris",GEOGCS["NTF",PRIMEM["Paris",2.33722917]],PROJECTION["Lambert_Conformal_Conic_1SP"]]',
      }),
    ).toThrow('registerCrs');
  });

  test('a zip: stored and deflated entries, folders left out', async () => {
    const entries = unzip(await fixture('bdtopo-batiment.zip').arrayBuffer());

    expect(entries.map((e) => e.name).sort()).toEqual([
      'batiment.cst',
      'batiment.dbf',
      'batiment.prj',
      'batiment.shp',
      'batiment.shx',
      'wfsrequest.txt',
    ]);
    expect(new TextDecoder().decode(await entries.find((e) => e.name === 'batiment.cst')?.bytes())).toBe('ISO-8859-1');
    expect(() => unzip(new ArrayBuffer(40))).toThrow('not a zip');
  });
});

describe('the CRS of a .prj', () => {
  test('an EPSG code, the ESRI name of Lambert-93, a Lambert and a Transverse Mercator from their parameters', () => {
    expect(crsOfWkt('PROJCS["RGF93 / Lambert-93",GEOGCS["RGF93"],AUTHORITY["EPSG","2154"]]')).toBe('EPSG:2154');
    expect(crsOfWkt('PROJCS["RGF93_Lambert_93",GEOGCS["GCS_RGF_1993"]]')).toBe('EPSG:2154');
    expect(crsOfWkt('GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984"]]')).toBe('EPSG:4326');

    const cc49 =
      crsOfWkt(`PROJCS["RGF93_CC49",GEOGCS["GCS_RGF_1993",DATUM["D_RGF_1993",SPHEROID["GRS_1980",6378137.0,298.257222101]],
      PRIMEM["Greenwich",0.0]],PROJECTION["Lambert_Conformal_Conic"],PARAMETER["False_Easting",1700000.0],
      PARAMETER["False_Northing",8200000.0],PARAMETER["Central_Meridian",3.0],PARAMETER["Standard_Parallel_1",48.25],
      PARAMETER["Standard_Parallel_2",49.75],PARAMETER["Latitude_Of_Origin",49.0]]`);
    const utm31 = crsOfWkt(`PROJCS["WGS_1984_UTM_Zone_31N",GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",
      SPHEROID["WGS_1984",6378137.0,298.257223563]]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],
      PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",3.0],PARAMETER["Scale_Factor",0.9996],
      PARAMETER["Latitude_Of_Origin",0.0]]`);
    const paris: [number, number] = [2.35, 48.85];

    expect(cc49 && getCrs(cc49).forward(paris)).toEqual(getCrs('EPSG:3949').forward(paris));
    expect(utm31 && getCrs(utm31).forward(paris)[0]).toBeCloseTo(getCrs('EPSG:32631').forward(paris)[0] ?? 0, 6);
  });
});

describe('CSV', () => {
  test('points from lon and lat columns; numbers read, codes kept; quotes; a BOM', () => {
    const csv = parseCsv(
      '﻿nom,code,lon,lat,population\n"Paris, 1er",75101,2.3417,48.8626,15917\nAin,01004,5.37,46.20,\n',
    );

    expect(csv.features).toHaveLength(2);
    expect(csv.features[0]).toMatchObject({
      geometry: { type: 'Point', coordinates: [2.3417, 48.8626] },
      properties: { nom: 'Paris, 1er', code: 75101, population: 15917 },
    });
    expect(csv.features[1]?.properties).toMatchObject({ code: '01004', population: '' });
  });

  test('semicolons and decimal commas; columns named; Lambert-93 reprojected; no position, no geometry', () => {
    const csv = parseCsv('id;X;Y\n1;652469,0;6862035,0\n2;;\n', { lon: 'X', lat: 'Y', crs: 'EPSG:2154' });

    expect(first(csv.features[0]?.geometry)).toEqual([expect.closeTo(2.3522, 3), expect.closeTo(48.8566, 3)]);
    expect(csv.features[1]?.geometry).toBeNull();
    expect(() => parseCsv('a,b\n1,2\n')).toThrow('no coordinates');
  });

  test('a WKT column: points, lines, polygons with holes, multi-geometries, Z, EMPTY', () => {
    const csv = parseCsv('name\twkt\nA\tPOLYGON ((0 0, 1 0, 1 1, 0 0), (0.2 0.2, 0.4 0.2, 0.2 0.4, 0.2 0.2))\n');

    expect(csv.features[0]?.geometry).toMatchObject({ type: 'Polygon' });
    expect(csv.features[0]?.properties).toEqual({ name: 'A' });
    expect(parseWktGeometry('POINT Z (2.35 48.85 35)')).toEqual({ type: 'Point', coordinates: [2.35, 48.85, 35] });
    expect(parseWktGeometry('MULTIPOINT ((1 2), (3 4))')).toEqual({
      type: 'MultiPoint',
      coordinates: [
        [1, 2],
        [3, 4],
      ],
    });
    expect(parseWktGeometry('LINESTRING (1 2, 3 4)')).toEqual({
      type: 'LineString',
      coordinates: [
        [1, 2],
        [3, 4],
      ],
    });
    expect(parseWktGeometry('MULTIPOLYGON (((0 0, 1 0, 0 1, 0 0)))')?.type).toBe('MultiPolygon');
    expect(parseWktGeometry('POINT EMPTY')).toBeNull();
    expect(parseWktGeometry('CIRCULARSTRING (0 0, 1 1, 2 0)')).toBeNull();
  });
});
