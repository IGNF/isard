/** A ground layer's place as the engine takes it: its box and its anchor in Mercator, from 0 to 1, y towards the south */
import { describe, expect, test } from 'bun:test';
import { groundCreation, mercatorBox } from '../../src/relief/ground.ts';

describe("a ground layer's place", () => {
  test('a box starts at its north-west corner: the north is the smallest y', () => {
    const [minX, minY, maxX, maxY] = mercatorBox([-90, 0, 90, 66.51326044311186]);

    expect(minX).toBeCloseTo(0.25, 12);
    expect(minY).toBeCloseTo(0.25, 12);
    expect(maxX).toBeCloseTo(0.75, 12);
    expect(maxY).toBeCloseTo(0.5, 12);
  });

  test('its anchor in Mercator, its uniforms by their types', () => {
    const made = groundCreation({ code: 'wgsl', anchor: [0, 0], uniforms: { level: 2 } });

    expect(made.code).toBe('wgsl');
    expect(made.anchorX).toBeCloseTo(0.5, 12);
    expect(made.anchorY).toBeCloseTo(0.5, 12);
    expect(Object.values(made)).toContainEqual(['level']);
  });
});
