/** The network layers: their nodes and edges checked */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

describe('networks', () => {
  const nodes = Float64Array.of(0, 0, 1, 1, 2, 2);
  const costs = new Float32Array(3);

  test('nodes must be pairs, edges pairs of existing nodes', async () => {
    const { map } = await create();

    expect(() => map.addNetwork({ nodes: Float64Array.of(0, 0, 1), edges: Uint32Array.of(0, 1), costs })).toThrow(
      'network nodes must be lon, lat pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 2), costs })).toThrow(
      'network edges must be node index pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 1, 3), costs })).toThrow(
      'network edge 1 refers to node 3, of 3 nodes',
    );
  });
});
