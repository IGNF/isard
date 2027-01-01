/** The widgets' logic (`isard_widgets`): the scale bar's lengths and the minimap's view, computed by the map module;
 * the coordinates' texts, by the geodesy texts module (the geocoding behind the search bar:
 * `test/services/services.test.ts`) */
import { describe, expect, test } from 'bun:test';
import {
  coordinatesText,
  getCrs,
  mgrsCoordinatesText,
  toMgrs,
  toUtm,
  utmCoordinatesText,
} from '../../typescript/src/generated/geodesy/geodesy.ts';
import {
  lengthLabel,
  minimapOutline,
  minimapView,
  roundLength,
  scaleBar,
} from '../../typescript/src/generated/map/module.ts';

describe('scale', () => {
  test('a round length: 1, 2 or 5 times a power of ten, at most the length given', () => {
    expect(roundLength(97)).toBe(50);
    expect(roundLength(250)).toBe(200);
    expect(roundLength(1999)).toBe(1000);
    expect(roundLength(0.7)).toBe(0.5);
  });

  test('metres under a kilometre, kilometres from there', () => {
    expect(lengthLabel(500)).toBe('500 m');
    expect(lengthLabel(2000)).toBe('2 km');
  });

  test('a bar: the longest round length within its width, none where the view sees no ground', () => {
    expect(scaleBar(0.3, 100)).toEqual({ length: 20, width: 67 });
    expect(Number.isNaN(scaleBar(Number.NaN, 100).width)).toBe(true);
  });
});

/** Positions over France and beyond, steps that land on no tie of a decimal writing */
const positions = Array.from({ length: 400 }, (_, i): [number, number] => [
  -5.1 + ((i * 0.137_913) % 14.6),
  41.2 + ((i * 0.071_357) % 10.3),
]);

/** How JavaScript writes a number for a person in French, the reference the control followed before Rust wrote it */
const french = (value: number, decimals: number) =>
  value.toLocaleString('fr-FR', { minimumFractionDigits: decimals, maximumFractionDigits: decimals });

describe('coordinates', () => {
  test.each([
    ['EPSG:2154', 'Lambert-93', 0],
    ['EPSG:2154', '', 2],
    ['EPSG:3857', 'Web Mercator', 1],
    ['EPSG:32631', '', 0],
    ['EPSG:4326', '', 6],
  ])('a position in %s written as JavaScript writes it in French, copied as toFixed', (name, label, decimals) => {
    const crs = getCrs(name);
    const geographic = name === 'EPSG:4326';

    positions.forEach((lonLat) => {
      const [x = 0, y = 0] = geographic ? lonLat : crs.forward(lonLat);
      const axes = geographic ? ['lon', 'lat'] : ['X', 'Y'];

      expect(coordinatesText(label, geographic, x, y, decimals)).toEqual([
        `${label ? `${label} ` : ''}${axes[0]} ${french(x, decimals)}  ${axes[1]} ${french(y, decimals)}`,
        `${x.toFixed(decimals)} ${y.toFixed(decimals)}`,
      ]);
    });
  });

  test('UTM and MGRS, a dash over the polar caps', () => {
    positions.forEach((lonLat) => {
      const utm = toUtm(lonLat);
      const written = `${utm.zone}${utm.hemisphere} ${Math.round(utm.easting)} ${Math.round(utm.northing)}`;

      expect(utmCoordinatesText(lonLat)).toEqual([`UTM ${written}`, written]);
      expect(mgrsCoordinatesText(lonLat)).toEqual([`MGRS ${toMgrs(lonLat)}`, toMgrs(lonLat)]);
    });
    expect(mgrsCoordinatesText([0, 85])).toEqual(['MGRS –', '']);
  });

  test('a dash where the projection gives no number', () => {
    expect(coordinatesText('Web Mercator', false, 0, Number.POSITIVE_INFINITY, 0)).toEqual(['Web Mercator –', '']);
  });
});

describe('minimap', () => {
  test('the same centre a few levels out, flat and north up, never under zoom 0', () => {
    expect(minimapView([2.35, 48.85], 12.5, 4)).toEqual({ center: [2.35, 48.85], zoom: 8.5, pitch: 0, bearing: 0 });
    expect(minimapView([0, 0], 2, 4).zoom).toBe(0);
  });

  test("the outline closes round the map's bounds from the south-west", () => {
    expect([...minimapOutline(2, 48, 3, 49)]).toEqual([2, 48, 3, 48, 3, 49, 2, 49, 2, 48]);
  });
});
