/** The network layers: what the page makes of a network's arrays for the engine, which checks them */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice } = await mapHarness();
const { networkGeometry } = await import('../../src/networks/network.ts');

describe('networks', () => {
  test('nodes and lines are Mercator offsets from the first node', async () => {
    await create();

    const { origin, nodes, linePoints } = networkGeometry({
      nodes: Float64Array.of(-180, 0, 0, 0),
      edges: Uint32Array.of(0, 1),
      lines: { start: Uint32Array.of(0, 2), points: Float64Array.of(-180, 0, 180, 0) },
    });

    expect([...origin]).toEqual([0, 0.5]);
    expect([...nodes]).toEqual([0, 0, 0.5, 0]);
    expect([...(linePoints ?? [])]).toEqual([0, 0, 1, 0]);
  });

  test('arrays that are not a network throw at once, the GPU lost too', async () => {
    const { map } = await create();
    const nodes = Float64Array.of(2, 48, 3, 48);
    const wrong = () => {
      expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 2) })).toThrow(
        'isard: network edge 0 refers to node 2, of 2 nodes',
      );
      expect(() => map.addNetwork({ nodes: nodes.subarray(1), edges: Uint32Array.of(0, 1) })).toThrow(
        'isard: network nodes must be lon, lat pairs (length 3)',
      );
    };

    wrong();
    await loseDevice(map);
    wrong();
  });
});
