/** Tactical graphics: their kind from their SIDC, their lines, arrows, areas and labels */
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Feature } from '../../src/data/features.ts';
import {
  mergeTactical,
  type TacticalGraphic,
  type TacticalKind,
  type TacticalOptions,
  type TacticalProperties,
  tacticalGraphic,
  tacticalKind,
} from '../../src/defense/module.api.ts';

interface TacticalFixture {
  tolerances: { degrees: number };
  graphics: {
    what: string;
    sidc: string;
    points: [number, number][];
    options?: TacticalOptions;
    kind: TacticalKind | null;
    graphic: TacticalGraphic | null;
  }[];
}

const fixture = JSON.parse(
  readFileSync(join(import.meta.dir, '../../../../tests/fixtures/tactical.json'), 'utf8'),
) as TacticalFixture;

/** A feature's numbers one after the other, and the rest of it (its properties, its kind of geometry) */
const split = ({ geometry, properties }: Feature<TacticalProperties>) => ({
  numbers: geometry && 'coordinates' in geometry ? [geometry.coordinates].flat(4) : [],
  rest: { type: geometry?.type, properties },
});

describe('tactical graphics against tests/fixtures/tactical.json', () => {
  test('each recorded code gives its kind and its graphic', () => {
    expect(fixture.graphics.length).toBeGreaterThan(50);
    fixture.graphics.forEach(({ what, sidc, points, options, kind, graphic }) => {
      const ours = tacticalGraphic(sidc, points, options);

      expect(tacticalKind(sidc) ?? null, what).toBe(kind);
      expect(ours === undefined, what).toBe(graphic === null);
      (['lines', 'areas', 'labels'] as const).forEach((part) => {
        const drawn = (ours?.[part].features ?? []).map(split);
        const recorded = (graphic?.[part].features ?? []).map(split);

        expect(
          drawn.map((feature) => feature.rest),
          what,
        ).toEqual(recorded.map((feature) => feature.rest));
        drawn.forEach((feature, i) => {
          const expected = recorded[i]?.numbers ?? [];

          expect(feature.numbers.length, what).toBe(expected.length);
          feature.numbers.forEach((number, j) => {
            expect(Math.abs(number - (expected[j] ?? Number.NaN)), what).toBeLessThanOrEqual(
              fixture.tolerances.degrees,
            );
          });
        });
      });
    });
  });
});

const LINE: [number, number][] = [
  [5, 45],
  [5.1, 45.05],
  [5.2, 45.05],
];

describe('tactical graphics', () => {
  test('their kind from the SIDC: the scheme G and the function, any affiliation and status', () => {
    expect(tacticalKind('GFGPGLB----KUSX')).toBe('boundary');
    expect(tacticalKind('ghgagLP-------X')).toBe('phase-line');
    expect(tacticalKind('GFGPOLAGM-****X')).toBe('main-attack');
    expect(tacticalKind('SFGPUCI----D---')).toBeUndefined();
    expect(tacticalGraphic('GFGPXXX--------', LINE)).toBeUndefined();
    expect(tacticalGraphic('GFGPGLB--------', [[5, 45]])).toBeUndefined();
  });

  test('a control point without its latitude is refused', () => {
    expect(() => tacticalGraphic('GFGPGLB--------', [[5, 45], [6] as never])).toThrow('isard: a control point');
  });

  test('the numeric SIDC (2525D and E, APP-6D and E): its symbol set 25, its entity, identity, status, echelon', () => {
    // Friend (3), present (0), division (21), boundary (110100)
    const boundary = tacticalGraphic('10032500211101000000', LINE);

    expect(tacticalKind('10032500211101000000')).toBe('boundary');
    expect(tacticalKind('10062500001403000000')).toBe('phase-line');
    expect(tacticalKind('10032500001514030000')).toBe('main-attack');
    expect(tacticalKind('10032500001514040000')).toBe('supporting-attack');
    expect(tacticalKind('10032500001502000000')).toBe('assembly-area');
    expect(tacticalKind('10032500001517000000')).toBe('objective');
    // Another symbol set (10: land units), another entity
    expect(tacticalKind('10031000001211000000')).toBeUndefined();
    expect(tacticalKind('10032500001102000000')).toBeUndefined();
    expect(boundary?.labels.features.map((f) => f.properties.text)).toEqual(['XX']);
    expect(boundary?.lines.features[0]?.properties).toMatchObject({ color: '#1c4f9c', planned: false });
    // Hostile (6), planned (1): red and dashed; suspect (5) as hostile, neutral (4), unknown (1)
    expect(tacticalGraphic('10062510001403000000', LINE)?.lines.features[0]?.properties).toMatchObject({
      color: '#d10a11',
      planned: true,
    });
    expect(tacticalGraphic('10052500001403000000', LINE)?.lines.features[0]?.properties.color).toBe('#d10a11');
    expect(tacticalGraphic('10042500001403000000', LINE)?.lines.features[0]?.properties.color).toBe('#00873e');
    expect(tacticalGraphic('10012500001403000000', LINE)?.lines.features[0]?.properties.color).toBe('#b38600');
    // The echelon given wins over the code's
    expect(tacticalGraphic('10032500211101000000', LINE, { echelon: 'III' })?.labels.features[0]?.properties.text).toBe(
      'III',
    );
  });

  test('a boundary and its echelon at its middle; a phase line named at both ends; colored by affiliation', () => {
    const boundary = tacticalGraphic('GFGPGLB--------', LINE, { echelon: 'XX' });
    const phase = tacticalGraphic('GHGAGLP--------', LINE, { name: 'BLUE' });

    expect(boundary?.lines.features[0]?.geometry).toEqual({ type: 'LineString', coordinates: LINE });
    expect(boundary?.labels.features.map((f) => f.properties.text)).toEqual(['XX']);
    expect(boundary?.lines.features[0]?.properties).toMatchObject({ color: '#1c4f9c', planned: false });
    expect(phase?.labels.features.map((f) => f.properties.text)).toEqual(['PL BLUE', 'PL BLUE']);
    // Hostile in red, planned (status A) dashed
    expect(phase?.lines.features[0]?.properties).toMatchObject({ color: '#d10a11', planned: true });
  });

  test("an axis of advance: an arrow from its start to its tip, the main attack's filled", () => {
    const main = tacticalGraphic('GFGPOLAGM------', LINE, { width: 2000, name: 'AXIS A' });
    const supporting = tacticalGraphic('GFGPOLAGS------', LINE, { width: 2000 });
    const ring = main?.lines.features[0]?.geometry;
    const points = ring?.type === 'LineString' ? ring.coordinates : [];

    expect(points.at(0)).toEqual(points.at(-1));
    // Its tip the last control point
    expect(points.some(([x, y]) => Math.abs((x ?? 0) - 5.2) < 1e-9 && Math.abs((y ?? 0) - 45.05) < 1e-9)).toBe(true);
    // As wide as asked at its start: 1 km either side of the first point
    const [lon = 0, lat = 0] = points[0] ?? [];

    expect(Math.abs(lat - 45) * 111_195).toBeGreaterThan(400);
    expect(Math.abs(lon - 5) * 111_195 * Math.cos((45 * Math.PI) / 180) + Math.abs(lat - 45) * 111_195).toBeLessThan(
      1500,
    );
    expect(main?.areas.features).toHaveLength(1);
    expect(supporting?.areas.features).toHaveLength(0);
    expect(main?.labels.features[0]?.properties.text).toBe('AXIS A');
  });

  test('areas closed and named in their middle; several graphics merged', () => {
    const area = tacticalGraphic(
      'GFGPGAA--------',
      [
        [5, 45],
        [5.1, 45],
        [5.1, 45.1],
      ],
      { name: 'EAGLE' },
    );
    const ring = area?.lines.features[0]?.geometry;

    expect(ring?.type === 'LineString' ? ring.coordinates.length : 0).toBe(4);
    expect(area?.labels.features[0]?.properties.text).toBe('AA EAGLE');
    expect(area?.labels.features[0]?.geometry).toEqual({
      type: 'Point',
      coordinates: [5.066666666666666, 45.03333333333333],
    });

    const merged = mergeTactical([area, undefined, tacticalGraphic('GFGPGLB--------', LINE)]);

    expect(merged.lines.features).toHaveLength(2);
    expect(merged.labels.features).toHaveLength(1);
  });
});
