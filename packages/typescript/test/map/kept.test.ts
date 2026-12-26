/** What the map keeps of a value given to one of its methods, for a new engine (src/map/kept.ts) */
import { describe, expect, test } from 'bun:test';
import { keptCopy } from '../../src/map/kept.ts';

describe('a value kept for a new engine', () => {
  test("is a copy: the caller's object and lists changed later do not change it; their items are the same", () => {
    const [a, b] = [{ id: 1 }, { id: 2 }];
    const given = { position: 100, layers: [a], other: [b] };
    const kept = keptCopy(given);

    given.layers.push(b);
    given.other.length = 0;
    given.position = 5;
    expect(kept).toEqual({ position: 100, layers: [a], other: [b] });
    expect(kept.layers[0]).toBe(a);
  });

  test('a list is copied, anything else kept as it is', () => {
    const list = [1, 2];
    const bytes = new Float32Array(2);

    expect(keptCopy(list)).toEqual([1, 2]);
    expect(keptCopy(list)).not.toBe(list);
    expect(keptCopy(bytes)).toBe(bytes);
    expect(keptCopy(undefined)).toBeUndefined();
    expect(keptCopy(3)).toBe(3);
  });
});
