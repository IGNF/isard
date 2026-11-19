/** The clipping volume: a box, a cylinder, a polygon given to the engine, and their handles */
import { describe, expect, test } from 'bun:test';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { create, canvasOf, restoreContext } = await mapHarness();

describe('the clipping volume', () => {
  const section = new Float32Array([217 / 255, 207 / 255, 193 / 255]);

  test('a box given to the engine: its foot, size, heading, what it cuts, its sections; cleared; set again in a new engine', async () => {
    const { map, engine } = await create();

    map.setClipVolume({ shape: 'box', position: [2, 48], altitude: 3, width: 10, length: 20, height: 4, heading: 30 });
    expect(engine.last('setClipVolume')).toEqual([
      Float64Array.of(2, 48, 3, 10, 20, 4, 30, 1, 1, 0),
      new Float64Array(),
      section,
    ]);
    map.setClipVolume({
      shape: 'box',
      position: [2, 48],
      width: 10,
      length: 20,
      height: 4,
      cut: 'outside',
      altitudeReference: 'sea',
      sectionColor: null,
    });
    expect(engine.last('setClipVolume')).toEqual([
      Float64Array.of(2, 48, 0, 10, 20, 4, 0, 0, 0, 0),
      new Float64Array(),
      new Float32Array(),
    ]);
    expect(map.getClipVolume()?.cut).toBe('outside');

    canvasOf(map).dispatch('webglcontextlost');
    await restoreContext(map);
    expect((map.engine as unknown as FakeEngine).last('setClipVolume')?.[0]).toEqual(
      Float64Array.of(2, 48, 0, 10, 20, 4, 0, 0, 0, 0),
    );

    map.setClipVolume(undefined);
    expect((map.engine as unknown as FakeEngine).args('clearClipVolume')).toHaveLength(1);
    expect(map.getClipVolume()).toBeUndefined();
  });

  test("a cylinder: its diameter; a polygon: its vertices' mean its foot, the vertices in metres east and north of it", async () => {
    const { map, engine } = await create();
    const metre = 111319.49;

    map.setClipVolume({ shape: 'cylinder', position: [2, 48], radius: 6, height: 10 });
    expect(engine.last('setClipVolume')?.[0]).toEqual(Float64Array.of(2, 48, 0, 12, 12, 10, 0, 1, 1, 1));

    map.setClipVolume({
      shape: 'polygon',
      polygon: [
        [0, 0],
        [10 / metre, 0],
        [0, 10 / metre],
      ],
      height: 5,
    });

    const [values, polygon] = engine.last('setClipVolume') ?? [];
    const foot = 10 / metre / 3;

    expect(values).toEqual(Float64Array.of(foot, foot, 0, 0, 0, 5, 0, 1, 1, 2));
    expect(Array.from(polygon as Float64Array).map((m) => Math.round(m * 1000) / 1000)).toEqual(
      [-10 / 3, -10 / 3, 20 / 3, -10 / 3, -10 / 3, 20 / 3].map((m) => Math.round(m * 1000) / 1000),
    );
  });

  test("a box's handles: a face dragged out widens it, the opposite face kept; each change told; gone without them", async () => {
    const { map, engine, container } = await create();
    // A metre a pixel at the equator, up the screen as it rises
    const metre = 111319.49;

    engine.projecting = (lon, lat, height) => [400 + lon * metre, 300 - lat * metre - height];
    map.setClipVolume({ shape: 'box', position: [0, 0], width: 20, length: 10, height: 4, handles: true });

    const overlay = container.children.find((c) => c.className === 'isard-overlay');
    const handles = overlay?.children.find((c) => c.className === 'isard-clipvolume');
    const discs = handles?.children[0]?.children.filter((c) => c.tagName === 'circle') ?? [];
    // The east face's disc: half the width east of the foot, half-way up
    const east = discs[1];
    const told: unknown[] = [];

    map.on('clipvolume', (volume) => told.push(volume));
    // Four faces, the top and the bottom, the middle
    expect(discs).toHaveLength(7);
    expect(Number(east?.getAttribute('cx'))).toBeCloseTo(410, 4);
    expect(Number(east?.getAttribute('cy'))).toBeCloseTo(298, 4);

    const event = (x: number, y: number) => ({
      button: 0,
      buttons: 1,
      clientX: x,
      clientY: y,
      pointerId: 1,
      stopPropagation() {},
    });

    east?.dispatch('pointerdown', event(410, 298));
    east?.dispatch('pointermove', event(414, 298));
    east?.dispatch('pointerup', event(414, 298));

    const box = map.getClipVolume();

    expect(box?.shape === 'box' && box.width).toBeCloseTo(24, 6);
    // Its center 2 m east: its west face where it was
    expect(box?.shape === 'box' && box.position[0] * metre).toBeCloseTo(2, 6);
    expect(told).toHaveLength(1);
    // A move with no button held: the drag over
    east?.dispatch('pointerdown', event(412, 298));
    east?.dispatch('pointermove', { ...event(420, 298), buttons: 0 });
    east?.dispatch('pointermove', event(430, 298));
    expect(told).toHaveLength(1);

    map.setClipVolume({ shape: 'box', position: [0, 0], width: 20, length: 10, height: 4 });
    expect(overlay?.children.some((c) => c.className === 'isard-clipvolume')).toBe(false);
  });

  test("a cylinder's rim and a polygon's vertex dragged: its radius, the vertex moved on the ground", async () => {
    const { map, engine, container } = await create();
    const metre = 111319.49;

    engine.projecting = (lon, lat, height) => [400 + lon * metre, 300 - lat * metre - height];

    const discs = () =>
      container.children
        .find((c) => c.className === 'isard-overlay')
        ?.children.find((c) => c.className === 'isard-clipvolume')
        ?.children[0]?.children.filter((c) => c.tagName === 'circle') ?? [];
    const event = (x: number, y: number) => ({
      button: 0,
      buttons: 1,
      clientX: x,
      clientY: y,
      pointerId: 1,
      stopPropagation() {},
    });

    map.setClipVolume({ shape: 'cylinder', position: [0, 0], radius: 5, height: 4, handles: true });

    // The rim, the top and the bottom, the middle
    const [rim] = discs();

    expect(discs()).toHaveLength(4);
    rim?.dispatch('pointerdown', event(405, 298));
    rim?.dispatch('pointermove', event(408, 298));
    rim?.dispatch('pointerup', event(408, 298));
    const cylinder = map.getClipVolume();

    expect(cylinder?.shape === 'cylinder' && cylinder.radius).toBeCloseTo(8, 6);

    map.setClipVolume({
      shape: 'polygon',
      polygon: [
        [0, 0],
        [1e-4, 0],
        [0, 1e-4],
      ],
      height: 4,
      handles: true,
    });

    const [first] = discs();

    // Three vertices, the top and the bottom, the middle; the ground under the pointer (x / 10, y / 10) degrees
    expect(discs()).toHaveLength(6);
    first?.dispatch('pointerdown', event(400, 300));
    first?.dispatch('pointermove', event(401, 300));
    first?.dispatch('pointerup', event(401, 300));

    const polygon = map.getClipVolume();

    // The metres east the ground moved under the pointer (a tenth of a degree at 30° north), at the vertex's latitude
    expect(polygon?.shape === 'polygon' && polygon.polygon[0]?.[0]).toBeCloseTo(0.1 * Math.cos(Math.PI / 6), 6);
    expect(polygon?.shape === 'polygon' && polygon.polygon[1]).toEqual([1e-4, 0]);
  });
});
