/** The clipping volume: given to the engine as it is, kept by the map, and its handles (its numbers are read in Rust:
 * `crates/domain/analysis/src/visibility/clip.rs`) */
import { describe, expect, test } from 'bun:test';
import type { ClipVolume } from '../../src/types.ts';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, loseDevice, restoreDevice } = await mapHarness();

describe('the clipping volume', () => {
  test('the volume given to the engine as it is (read in Rust); kept; set again in a new engine; removed', async () => {
    const { map, engine } = await create();
    const box: ClipVolume = { shape: 'box', position: [2, 48], width: 10, length: 20, height: 4, cut: 'outside' };

    map.setClipVolume(box);
    expect(engine.last('setClipVolume')).toEqual([box]);
    expect(map.getClipVolume()?.cut).toBe('outside');

    await loseDevice(map);
    await restoreDevice();
    expect((map.engine as unknown as FakeEngine).last('setClipVolume')).toEqual([box]);

    map.setClipVolume(undefined);
    expect((map.engine as unknown as FakeEngine).last('setClipVolume')).toEqual([undefined]);
    expect(map.getClipVolume()).toBeUndefined();
  });

  test('its handles drawn where the engine says; a drag told and set; gone without them', async () => {
    const { map, engine, container } = await create();
    const fake = engine as unknown as Record<string, unknown>;
    const drags: unknown[][] = [];
    const box: ClipVolume = { shape: 'box', position: [0, 0], width: 20, length: 10, height: 4, handles: true };

    // An edge, one out of sight, a handle, the one that moves the volume
    fake.clipVolumeHandles = () =>
      Float64Array.of(2, 1, 2, 3, 4, ...Array(4).fill(Number.NaN), 410, 298, 0, 400, 290, 1);
    fake.dragClipVolume = (...args: unknown[]) => {
      drags.push(args);

      return { width: 24, position: [1, 0] };
    };
    map.setClipVolume(box);

    const overlay = container.children.find((c) => c.className === 'isard-overlay');
    const shapes = overlay?.children.find((c) => c.className === 'isard-clipvolume')?.children[0]?.children ?? [];
    const lines = shapes.filter((c) => c.tagName === 'line');
    const [size, middle] = shapes.filter((c) => c.tagName === 'circle');
    const told: unknown[] = [];

    map.on('clipvolume', (volume) => told.push(volume));
    expect(lines).toHaveLength(2);
    expect(lines.filter((line) => line.style.display === 'none')).toHaveLength(1);
    expect(size?.getAttribute('cx')).toBe('410');
    expect(middle?.getAttribute('class')).toBe('isard-clipvolume-move');

    const event = (x: number, y: number) => ({
      button: 0,
      buttons: 1,
      clientX: x,
      clientY: y,
      pointerId: 1,
      stopPropagation() {},
    });

    size?.dispatch('pointerdown', event(410, 298));
    size?.dispatch('pointermove', event(414, 298));
    size?.dispatch('pointerup', event(414, 298));

    // The volume where it was pressed, the handle's number, the pointer then and now, the ground under it then
    const [volume, index, drag] = drags[0] ?? [];

    expect([volume, index]).toEqual([box, 0]);
    expect([...(drag as Float64Array)].slice(0, 4)).toEqual([410, 298, 414, 298]);
    expect(map.getClipVolume()).toEqual({ ...box, width: 24, position: [1, 0] });
    expect(told).toEqual([map.getClipVolume()]);

    // A move with no button held: the drag over
    size?.dispatch('pointerdown', event(412, 298));
    size?.dispatch('pointermove', { ...event(420, 298), buttons: 0 });
    size?.dispatch('pointermove', event(430, 298));
    expect(told).toHaveLength(1);

    map.setClipVolume({ ...box, handles: false });
    expect(overlay?.children.some((c) => c.className === 'isard-clipvolume')).toBe(false);
  });
});
