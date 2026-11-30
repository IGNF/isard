import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { GENERATED_ROOF, roofNumber, roofShapeOf } from '../../src/city/roofs.ts';
import { metresAt } from '../../src/util/geo.ts';

describe('roofs', () => {
  test("OpenStreetMap's shapes as the table the Rust holds too (tests/fixtures/roof-shapes.json)", () => {
    const fixture = JSON.parse(
      readFileSync(join(import.meta.dir, '../../../../tests/fixtures/roof-shapes.json'), 'utf8'),
    ) as {
      shapes: Record<string, number | null>;
    };

    Object.entries(fixture.shapes).forEach(([shape, number]) => {
      expect({ [shape]: roofNumber(shape) ?? null }).toEqual({ [shape]: number });
    });
  });

  test("OpenStreetMap's shapes as the engine's, the others as the nearest, generated apart", () => {
    expect(['flat', 'hipped', 'gabled', 'pyramidal', 'mansard'].map(roofNumber)).toEqual([1, 2, 3, 4, 5]);
    expect(roofNumber('gambrel')).toBe(5);
    expect(roofNumber('generated')).toBe(GENERATED_ROOF);
    expect(roofNumber('wave')).toBeUndefined();
  });

  test('a shape the engine does not know: none from the data, generated in generated, as the extrusions read it', () => {
    expect(roofShapeOf({ 'roof:shape': 'wave' }, 'data')).toBeUndefined();
    expect(roofShapeOf({ 'roof:shape': 'wave' }, 'generated')).toBe('generated');
    expect(roofShapeOf({ 'roof:shape': 'gabled' }, 'flat')).toBeUndefined();
    expect(roofShapeOf(undefined, 'generated')).toBe('generated');
  });

  test('the metres per Mercator unit: the circumference at the equator, half at 60°', () => {
    expect(metresAt(0.5)).toBeCloseTo(40_075_016.686, 3);
    // 60° north: y = (1 - ln(tan(π/4 + π/6)) / π) / 2
    const y = (1 - Math.log(Math.tan(Math.PI / 4 + Math.PI / 6)) / Math.PI) / 2;

    expect(metresAt(y) / metresAt(0.5)).toBeCloseTo(0.5, 9);
  });
});
