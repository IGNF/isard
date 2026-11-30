/** A circle layer's own settings, past its per-feature style: its blur (#465) */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create } = await mapHarness();

describe('a circle layer', () => {
  test('its blur sent to the engine at its creation and by setStyle', async () => {
    const { map, engine } = await create();
    const circles = map.addCircles({
      data: { type: 'Feature', geometry: { type: 'Point', coordinates: [2, 48] }, properties: {} },
      blur: 1,
    });

    expect(engine.args('setCircleBlur')).toEqual([[circles.id, 1]]);

    circles.setStyle({ blur: 0.25 });
    expect(engine.args('setCircleBlur').at(-1)).toEqual([circles.id, 0.25]);
  });

  test('sharp by default', async () => {
    const { map, engine } = await create();

    map.addCircles({ data: [] });
    expect(engine.args('setCircleBlur').at(-1)?.[1]).toBe(0);
  });
});
