/**
 * The files a feature layer reads (`data/files.ts`, `isard_data::features::formats`), through a map: a Shapefile's
 * parts found in its zip and inflated by the platform, its `.prj` placed, its texts in the encoding its `.cpg` names
 * (the module's, or the browser's `TextDecoder` for another), a CSV's columns and CRS. The readers' own cases are the
 * Rust tests' and `feature-formats.test.ts`'s.
 */
import { describe, expect, test } from 'bun:test';
import { join } from 'node:path';
import type { FeatureFile } from '../../src/generated/data/files.ts';
import { getCrs } from '../../src/generated/geodesy/geodesy.ts';
import { crsOfWkt } from '../../src/geodesy/wkt.ts';
import type { Position } from '../../src/util/geojson.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const fixture = async (name: string) =>
  new Uint8Array(await Bun.file(join(import.meta.dir, 'fixtures/shapefile', name)).arrayBuffer());

/** The first position of a feature's geometry */
const first = (geometry: unknown): Position | undefined => {
  let c: unknown = geometry && typeof geometry === 'object' && 'coordinates' in geometry ? geometry.coordinates : [];

  while (Array.isArray(c) && Array.isArray(c[0])) c = c[0];

  return Array.isArray(c) ? (c as Position) : undefined;
};

/** The features of a file given to a fill layer (or a circle layer), once read */
const read = async (data: FeatureFile, kind: 'fills' | 'circles' = 'fills') => {
  const { map } = await create();
  const layer = kind === 'fills' ? map.addFills({ data }) : map.addCircles({ data });

  expect(layer.features()).toHaveLength(0);
  await layer.whenLoaded();

  return layer.features();
};

/** A `.shp` of polygons from rings (x, y), each ring one part: its header and one record */
const shp = (rings: number[][][]): Uint8Array => {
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

  return new Uint8Array(view.buffer);
};

/** A `.dbf` of one character field `name`, its records' bytes as given */
const dbf = (name: string, records: Uint8Array[]): Uint8Array => {
  const width = Math.max(1, ...records.map((r) => r.length));
  const header = 32 + 32 + 1;
  const bytes = new Uint8Array(header + records.length * (1 + width) + 1).fill(0x20, header);
  const view = new DataView(bytes.buffer);

  bytes[0] = 3;
  view.setUint32(4, records.length, true);
  view.setUint16(8, header, true);
  view.setUint16(10, 1 + width, true);
  bytes.set(new TextEncoder().encode(name), 32);
  bytes[32 + 11] = 'C'.charCodeAt(0);
  bytes[32 + 16] = width;
  bytes[64] = 0x0d;
  records.forEach((record, i) => {
    bytes.set(record, header + i * (1 + width) + 1);
  });
  bytes[bytes.length - 1] = 0x1a;

  return bytes;
};

/** A zip archive of entries (name, compression, bytes as compressed): what isard reads of one, no checksum */
const zip = (entries: [name: string, method: number, data: Uint8Array][]): Uint8Array => {
  const locals: Uint8Array[] = [];
  const directory: Uint8Array[] = [];
  let at = 0;

  for (const [name, method, data] of entries) {
    const text = new TextEncoder().encode(name);
    const local = new DataView(new ArrayBuffer(30));
    const central = new DataView(new ArrayBuffer(46));

    local.setUint32(0, 0x04034b50, true);
    local.setUint16(8, method, true);
    local.setUint16(26, text.length, true);
    central.setUint32(0, 0x02014b50, true);
    central.setUint16(10, method, true);
    central.setUint32(20, data.length, true);
    central.setUint16(28, text.length, true);
    central.setUint32(42, at, true);
    locals.push(new Uint8Array(local.buffer), text, data);
    directory.push(new Uint8Array(central.buffer), text);
    at += 30 + text.length + data.length;
  }

  const end = new DataView(new ArrayBuffer(22));

  end.setUint32(0, 0x06054b50, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(16, at, true);

  return new Uint8Array(Buffer.concat([...locals, ...directory, new Uint8Array(end.buffer)]));
};

describe('Shapefile', () => {
  test("the BD TOPO's buildings (a zip): Lambert-93 to longitudes and latitudes, Latin-1 attributes", async () => {
    const buildings = await read({ bytes: await fixture('bdtopo-batiment.zip'), format: 'shapefile' });
    const building = buildings[0];

    expect(buildings).toHaveLength(40);
    expect(building?.geometry?.type).toBe('Polygon');
    expect(first(building?.geometry)?.slice(0, 2)).toEqual([expect.closeTo(2.4212, 4), expect.closeTo(48.8444, 4)]);
    // Read in the encoding its .cst names, dates and logicals read
    expect(building?.properties).toMatchObject({
      nature: 'Indifférenciée',
      constructi: true,
      date_creat: '2014-05-19',
      methode_d0: 'Pas de Z',
    });
  });

  test("the communes of ADMIN EXPRESS in EPSG:4326 written latitude first, as their .prj's axes say", async () => {
    const communes = await read({ bytes: await fixture('admin-express-commune.zip'), format: 'shapefile' });

    expect(communes.map((f) => f.properties.nom_offici)).toContain('Fontenay-sous-Bois');
    expect(first(communes[0]?.geometry)).toEqual([expect.closeTo(2.4563, 4), expect.closeTo(48.8465, 4)]);
    // A commune's code keeps its leading zero (a character field)
    expect(communes[0]?.properties.code_insee).toBe('94033');
  });

  test('a zip whose .dbf inflates out of proportion is refused', async () => {
    const { map } = await create();
    // 300 MB of zeros, past the 256 MB a part may take, in 300 KB
    const zeros = Bun.deflateSync(new Uint8Array(300 << 20), { windowBits: -15 });
    const layer = map.addFills({
      data: {
        bytes: zip([
          ['a.shp', 0, shp([])],
          ['a.dbf', 8, zeros],
        ]),
        format: 'shapefile',
      },
    });

    await expect(layer.whenLoaded()).rejects.toThrow('out of proportion');
  });

  test('its parts given one by one; a .cpg the module does not read decoded by the browser', async () => {
    const ring = [
      [0, 0],
      [0, 1],
      [1, 1],
      [0, 0],
    ];
    // « Москва » in Windows-1251
    const moscow = Uint8Array.from([0xcc, 0xee, 0xf1, 0xea, 0xe2, 0xe0]);
    const [feature] = await read({
      parts: { shp: shp([ring]), dbf: dbf('NAME', [moscow]), cpg: '1251' },
      format: 'shapefile',
    });

    expect(feature?.properties).toEqual({ NAME: 'Москва' });
  });

  test('not a Shapefile; a .prj it cannot place', async () => {
    const { map } = await create();
    const garbage = map.addFills({ data: { parts: { shp: new Uint8Array(120) }, format: 'shapefile' } });
    const paris = map.addFills({
      data: {
        parts: {
          shp: shp([]),
          prj: 'PROJCS["NTF_Paris",GEOGCS["NTF",PRIMEM["Paris",2.33722917]],PROJECTION["Lambert_Conformal_Conic_1SP"]]',
        },
        format: 'shapefile',
      },
    });

    await expect(garbage.whenLoaded()).rejects.toThrow('Shapefile');
    await expect(paris.whenLoaded()).rejects.toThrow('registerCrs');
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
  const bytes = (text: string) => new TextEncoder().encode(text);

  test('points from lon and lat columns; a column of numbers or of texts; quotes; a BOM', async () => {
    const features = await read(
      {
        bytes: bytes(
          '\ufeffnom,code,lon,lat,population\n"Paris, 1er",75101,2.3417,48.8626,15917\nAin,01004,5.37,46.20,\n',
        ),
        format: 'csv',
      },
      'circles',
    );

    expect(features).toHaveLength(2);
    expect(first(features[0]?.geometry)).toEqual([expect.closeTo(2.3417, 9), expect.closeTo(48.8626, 9)]);
    expect(features[0]?.properties).toMatchObject({ nom: 'Paris, 1er', code: '75101', population: 15917 });
    expect(features[1]?.properties).toMatchObject({ code: '01004', population: null });
  });

  test('semicolons and decimal commas; columns named; Lambert-93 reprojected; no position, no geometry', async () => {
    const features = await read(
      { bytes: bytes('id;X;Y\n1;652469,0;6862035,0\n2;;\n'), format: 'csv', lon: 'X', lat: 'Y', crs: 'EPSG:2154' },
      'circles',
    );

    expect(first(features[0]?.geometry)).toEqual([expect.closeTo(2.3522, 3), expect.closeTo(48.8566, 3)]);
    expect(features[1]?.geometry).toBeNull();
  });

  test('positions in metres without their CRS are told once, with the option to give', async () => {
    const warn = console.warn;
    const said: string[] = [];

    console.warn = (...what: unknown[]) => said.push(what.join(' '));
    try {
      await read({ bytes: bytes('x,y\n2.35,48.85\n'), format: 'csv' }, 'circles');
      expect(said).toEqual([]);
      await read({ bytes: bytes('x,y\n652000,6862000\n'), format: 'csv' }, 'circles');
      await read({ bytes: bytes('x,y\n653000,6863000\n'), format: 'csv' }, 'circles');
      expect(said).toHaveLength(1);
      expect(said[0]).toContain("crs: 'EPSG:2154'");
      expect(said[0]).toContain('652000, 6862000');
    } finally {
      console.warn = warn;
    }
  });

  test('a WKT column of polygons with holes; a CSV without coordinates refused', async () => {
    const features = await read({
      bytes: bytes('name\twkt\nA\tPOLYGON ((0 0, 1 0, 1 1, 0 0), (0.2 0.2, 0.4 0.2, 0.2 0.4, 0.2 0.2))\n'),
      format: 'csv',
    });
    const { map } = await create();

    expect(features[0]?.geometry).toMatchObject({ type: 'Polygon' });
    expect(features[0]?.properties).toEqual({ name: 'A' });
    await expect(map.addCircles({ data: { bytes: bytes('a,b\n1,2\n'), format: 'csv' } }).whenLoaded()).rejects.toThrow(
      'no coordinates',
    );
  });
});

describe('a Shapefile by its URL, a part beside it that does not come', () => {
  const url = 'https://data.test/roads.shp';
  const square = [
    [2, 48],
    [2, 49],
    [3, 49],
    [2, 48],
  ];
  /** The Shapefile read, its `.prj` answered with `status`, no other part */
  const answered = async (status: number) => {
    const { map } = await create();
    const own = globalThis.fetch;

    globalThis.fetch = (async (asked: RequestInfo | URL) => {
      const name = String(asked instanceof Request ? asked.url : asked);

      if (name === url) return new Response(shp([square]) as Uint8Array<ArrayBuffer>);

      return new Response('', { status: name.endsWith('.prj') ? status : 404 });
    }) as typeof fetch;

    const layer = map.addFills({ data: { url, format: 'shapefile' } });

    return layer
      .whenLoaded()
      .then(
        () => layer.features().length,
        (error: unknown) => String(error),
      )
      .finally(() => {
        globalThis.fetch = own;
      });
  };

  test('missing (404, or the 403 of an object store): read without it', async () => {
    expect(await answered(404)).toBe(1);
    expect(await answered(403)).toBe(1);
  });

  test("the server's failure is the layer's: its features would stand elsewhere", async () => {
    expect(await answered(503)).toContain('503');
  });
});
