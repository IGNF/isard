/** Lines of sight: the wait for the engine's measure, the lines drawn given to it as the page wrote them */
import { describe, expect, test } from 'bun:test';
import type { LineOfSightOptions, LineOfSightResult } from '../../src/generated/types.ts';
import { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice, restoreDevice, reported } = await mapHarness();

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

  test('a line the engine refuses throws and is not kept: the lines before it go on, moved or added after', async () => {
    const { map, engine } = await create();
    const wrong = { from: [6, 45] } as unknown as LineOfSightOptions;
    const line = map.addLineOfSight({ from: [6, 45], to: [6.1, 45] });

    expect(() => map.addLineOfSight(wrong)).toThrow('from and to');
    expect(() => line.setEnds(wrong)).toThrow('from and to');
    map.addLineOfSight({ from: [7, 45], to: [7.1, 45] });
    expect(engine.last('setSightLines')?.[0]).toEqual([
      { from: [6, 45], to: [6.1, 45] },
      { from: [7, 45], to: [7.1, 45] },
    ]);
  });

  test('a wrong line added while the device is lost is reported and left out of the map restored', async () => {
    const { map } = await create();

    map.addLineOfSight({ from: [6, 45], to: [6.1, 45] });
    await loseDevice(map);
    map.addLineOfSight({ from: [6, 45] } as unknown as LineOfSightOptions);
    await restoreDevice();

    expect(reported.map(String)).toEqual(['Error: isard: line of sight: from and to']);
    expect((map.engine as unknown as FakeEngine).last('setSightLines')?.[0]).toEqual([
      { from: [6, 45], to: [6.1, 45] },
    ]);
  });
});
