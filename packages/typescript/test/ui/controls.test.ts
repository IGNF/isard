/** The scale bar's lengths (the geocoding behind the search bar: `test/services/services.test.ts`) */
import { describe, expect, test } from 'bun:test';
import { lengthLabel, roundLength } from '../../src/ui/scale.ts';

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
});
