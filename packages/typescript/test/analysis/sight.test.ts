/** Lines of sight: the wait for the engine's measure, the lines drawn given to it as the page wrote them */
import { describe, expect, test } from 'bun:test';
import type { LineOfSightResult } from '../../src/types.api.ts';
import { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

const engineOf = (engine: unknown): FakeEngine => {
  if (!(engine instanceof FakeEngine)) throw new Error('not the fake engine');

  return engine;
};

/** A line 1000 m long stopped at a quarter of it, as the engine answers */
const STOPPED: LineOfSightResult = {
  visible: false,
  distance: 1000,
  obstacle: { lonLat: [6.025, 45], height: 3.775, distance: 250 },
  altitudes: [101.7, 110],
  profile: [],
};

describe('lines of sight', () => {
  test("measured once the engine has: its ends given as the page wrote them, the engine's result handed back", async () => {
    const { map, engine: recorded } = await create();
    const engine = engineOf(recorded);
    const measured = map.lineOfSight({ from: [6, 45], to: [6.1, 45, 10] }, { timeout: 2000 });

    // A frame later
    await new Promise((resolve) => setTimeout(resolve, 60));
    engine.sight = STOPPED;

    expect(await measured).toBe(STOPPED);
    expect(engine.last('lineOfSight')?.[0]).toEqual({ from: [6, 45], to: [6.1, 45, 10] });
  });

  test('past its timeout, rejected', async () => {
    const { map } = await create();

    await expect(map.lineOfSight({ from: [6, 45], to: [6.01, 45] }, { timeout: 0 })).rejects.toThrow('in time');
  });

  test('drawn: each line as the page wrote it; its ends moved; none once removed', async () => {
    const { map, engine } = await create();
    const line = map.addLineOfSight({ from: [6, 45, 3], to: [6.1, 45], visibleColor: '#00ff00', width: 4 });
    const drawn = () => engine.last('setSightLines')?.[0];

    expect(drawn()).toEqual([{ from: [6, 45, 3], to: [6.1, 45], visibleColor: '#00ff00', width: 4 }]);
    line.setEnds({ from: [6, 45, 3], to: [6.2, 45] });
    expect(drawn()).toEqual([{ from: [6, 45, 3], to: [6.2, 45], visibleColor: '#00ff00', width: 4 }]);
    line.remove();
    expect(drawn()).toEqual([]);
  });
});
