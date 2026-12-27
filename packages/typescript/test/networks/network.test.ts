/** The network layers: what the page makes of a network's arrays for the engine, which checks them */
import { describe, expect, test } from 'bun:test';
import { networkGeometry } from '../../src/networks/network.ts';

describe('networks', () => {
  test('nodes and lines are Mercator offsets from the first node', () => {
    const { origin, nodes, linePoints } = networkGeometry({
      nodes: Float64Array.of(-180, 0, 0, 0),
      edges: Uint32Array.of(0, 1),
      lines: { start: Uint32Array.of(0, 2), points: Float64Array.of(-180, 0, 180, 0) },
    });

    expect([...origin]).toEqual([0, 0.5]);
    expect([...nodes]).toEqual([0, 0, 0.5, 0]);
    expect([...(linePoints ?? [])]).toEqual([0, 0, 1, 0]);
  });
});
