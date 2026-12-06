/** The map under the fingers, the keys and the pointer: touch gestures, the keyboard, hover and picking */
import { describe, expect, mock, test } from 'bun:test';
import type { Point } from '../../src/types.ts';
import type { PickResult } from '../../src/wasm/isard_webgpu.js';
import type { FakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, create, canvasOf, GeoMap } = await mapHarness();

type Map = Awaited<ReturnType<typeof GeoMap.create>>;

describe('touch', () => {
  /** Two fingers put down at `a` and `b`, then moved by their steps in turn, as a touch screen sends them */
  const twoFingers = (map: Map, a: Point, b: Point, steps: [Point, Point][]) => {
    const canvas = canvasOf(map);
    const at = [a, b];
    const send = (type: string, id: number) => {
      const [clientX, clientY] = at[id] ?? [0, 0];

      canvas.dispatch(type, { pointerId: id, pointerType: 'touch', button: 0, clientX, clientY, timeStamp: 0 });
    };

    send('pointerdown', 0);
    send('pointerdown', 1);
    steps.forEach((step) => {
      step.forEach(([dx, dy], id) => {
        const [x, y] = at[id] ?? [0, 0];

        at[id] = [x + dx, y + dy];
        send('pointermove', id);
      });
    });
    send('pointerup', 1);
    send('pointerup', 0);
  };
  const pitched = (engine: FakeEngine) => engine.args('rotate').reduce((sum, [, pitch]) => sum + Number(pitch ?? 0), 0);

  test('two fingers side by side moving up together tilt the map, as MapLibre takes them', async () => {
    const { map, engine } = await create();

    twoFingers(
      map,
      [300, 400],
      [500, 400],
      Array.from({ length: 10 }, (): [Point, Point] => [
        [0, -8],
        [1, -8],
      ]),
    );
    // 80 pixels up, at half a degree per pixel of the fingers' midpoint: about 40°, the first pixels telling the gesture
    expect(pitched(engine)).toBeGreaterThan(30);
    expect(engine.args('zoomAt').length).toBe(0);
    expect(engine.args('pan').length).toBe(0);
  });

  test('two fingers spreading apart zoom, without a tilt', async () => {
    const { map, engine } = await create();

    twoFingers(
      map,
      [300, 400],
      [500, 400],
      Array.from({ length: 10 }, (): [Point, Point] => [
        [-8, 0],
        [8, 0],
      ]),
    );
    expect(engine.args('zoomAt').length).toBeGreaterThan(0);
    expect(pitched(engine)).toBe(0);
  });
});

describe('keyboard and accessibility', () => {
  test('by default the canvas is focusable and the container listens to the keys', async () => {
    const { map, container } = await create({ ariaLabel: 'Flood map' });
    const canvas = canvasOf(map);

    expect(canvas.getAttribute('role')).toBe('application');
    expect(canvas.getAttribute('aria-roledescription')).toBe('map');
    expect(canvas.getAttribute('aria-label')).toBe('Flood map');
    expect(canvas.tabIndex).toBe(0);
    expect(container.listeners.get('keydown')?.size).toBe(1);
  });

  test('gestures: { keyboard: false } keeps the gestures, not the keys; set again, the keys back', async () => {
    const { map } = await create({ gestures: { keyboard: false } });
    const canvas = canvasOf(map);

    expect(canvas.getAttribute('role')).toBe('region');
    expect(canvas.getAttribute('aria-label')).toBe('Map');
    expect(canvas.tabIndex).toBe(-1);
    expect(canvas.listeners.get('pointerdown')?.size).toBe(1);
    expect(map.getGestures()).toMatchObject({ keyboard: false, dragPan: true, zoomSpeed: 1 });

    map.setGestures({ keyboard: true, zoomSpeed: 2 });
    expect(canvas.getAttribute('role')).toBe('application');
    expect(canvas.tabIndex).toBe(0);
    expect(map.getGestures()).toMatchObject({ keyboard: true, zoomSpeed: 2 });
  });

  test('a map that is not interactive takes no key whatever the gestures', async () => {
    const { map, container } = await create({ interactive: false, gestures: { keyboard: true } });

    expect(canvasOf(map).getAttribute('role')).toBe('region');
    expect(canvasOf(map).tabIndex).toBe(-1);
    expect(container.listeners.get('keydown')?.size ?? 0).toBe(0);
    expect(canvasOf(map).listeners.get('pointerdown')?.size ?? 0).toBe(0);
  });
});

describe('hover', () => {
  const hit: PickResult = { x: 10, y: 20, lonLat: [1, 2] };

  test("'hover' comes with the next frame, with the position under the pointer", async () => {
    const { map } = await create();
    const hover = mock((_e: unknown) => {});

    map.on('hover', hover);
    map.hover([30, 40]);
    expect(hover).not.toHaveBeenCalled();
    frames.run();
    expect(hover).toHaveBeenCalledWith({ point: [30, 40], lonLat: [3, 4] });
    // Once per pointer position
    map.requestRender();
    frames.flush();
    expect(hover).toHaveBeenCalledTimes(1);
  });

  test('pickFeature: the pass asked at once, its answer polled frame after frame, the feature resolved', async () => {
    const { map, engine } = await create();
    const line = map.addLines({
      data: {
        type: 'Feature',
        geometry: {
          type: 'LineString',
          coordinates: [
            [0, 0],
            [1, 1],
          ],
        },
        properties: { n: 1 },
      },
    });

    engine.polls = [undefined, { ...hit, hit: { layer: line.id, index: 0 } }];

    const picked = map.pickFeature([10, 20], { radius: 3, layers: [line] });

    expect(engine.last('requestPick')).toEqual([10, 20, 3, Uint32Array.of(line.id)]);
    frames.run();
    frames.run();
    expect((await picked)?.feature?.properties).toEqual({ n: 1 });
    // The engine refusing: undefined at once
    engine.canPick = false;
    expect(await map.pick([1, 1])).toBeUndefined();
  });

  test("pickFeature: a custom layer that picks, asked for what it drew there, its answer the hit's object", async () => {
    const { map, engine } = await create();
    const asked: unknown[] = [];
    const custom = map.addCustomLayer({
      renderingMode: '3d',
      render: () => {},
      pick: (point) => {
        asked.push(point);

        return { name: 'knot' };
      },
    });
    // Without pick: not drawn into the picking pass
    map.addCustomLayer({ render: () => {} });

    expect(engine.args('addCustomLayer').map(([, depth, pickable]) => [depth, pickable])).toEqual([
      [true, true],
      [false, false],
    ]);

    engine.polls = [{ ...hit, hit: { layer: custom.id, index: 0 } }];

    const picked = map.pickFeature([10, 20]);

    frames.run();
    expect(await picked).toEqual({ layer: custom, index: 0, feature: undefined, object: { name: 'knot' } });
    expect(asked).toEqual([[10, 20]]);
  });

  test('no picking while nobody listens to hoverfeature', async () => {
    const { map, engine } = await create();

    map.on('hover', () => {});
    map.hover([1, 1]);
    frames.flush();
    expect(engine.args('requestPick')).toEqual([]);
  });

  test('hoverfeature: asked after the frame with the hoverPicking options, polled until the answer', async () => {
    const { map, engine } = await create();
    const line = map.addLines({
      data: {
        type: 'Feature',
        geometry: {
          type: 'LineString',
          coordinates: [
            [0, 0],
            [1, 1],
          ],
        },
        properties: { n: 1 },
      },
    });

    map.hoverPicking = { radius: 5, layers: [line] };

    const found = mock((_e: unknown) => {});
    const off = map.on('hoverfeature', found);

    map.hover([10, 20]);
    frames.run();
    expect(engine.last('requestPick')).toEqual([10, 20, 5, Uint32Array.of(line.id)]);
    // Not ready on the first poll: polled again, without a frame drawn
    engine.polls = [undefined, { ...hit, hit: { layer: line.id, index: 0 } }];

    const renders = engine.args('render').length;

    frames.run();
    expect(found).not.toHaveBeenCalled();
    frames.run();
    expect(engine.args('render').length).toBe(renders);
    expect(found).toHaveBeenCalledTimes(1);

    const event = found.mock.calls[0]?.[0] as {
      point: unknown;
      lonLat: unknown;
      hit: { layer: unknown; index: number; feature: { properties: unknown } };
    };

    expect(event.point).toEqual([10, 20]);
    expect(event.lonLat).toEqual([1, 2]);
    expect(event.hit.layer).toBe(line);
    expect(event.hit.index).toBe(0);
    expect(event.hit.feature.properties).toEqual({ n: 1 });
    expect(frames.pending).toBe(0);
    // Not listened to any more: no picking
    off();
    map.hover([11, 21]);
    frames.flush();
    expect(engine.args('requestPick').length).toBe(1);
  });

  test('a hit on a removed layer has no feature hit', async () => {
    const { map, engine } = await create();
    const found = mock((_e: unknown) => {});

    map.on('hoverfeature', found);
    map.hover([1, 1]);
    frames.run();
    engine.polls = [{ ...hit, hit: { layer: 999, index: 3 } }];
    frames.run();
    expect(found.mock.calls[0]?.[0]).toMatchObject({ hit: undefined });
  });

  test('one poll loop at most: a new pointer position replaces the request in flight', async () => {
    const { map, engine } = await create();

    map.on('hoverfeature', () => {});
    map.hover([1, 1]);
    frames.run();
    map.hover([2, 2]);
    // The poll and the frame
    expect(frames.pending).toBe(2);
    frames.run();
    expect(engine.args('requestPick').length).toBe(2);
    expect(frames.pending).toBe(1);
  });

  test('no poll when the engine cannot pick', async () => {
    const { map, engine } = await create();

    map.on('hoverfeature', () => {});
    engine.canPick = false;
    map.hover([1, 1]);
    frames.run();
    expect(engine.args('requestPick').length).toBe(1);
    frames.flush();
    expect(engine.args('pollPick')).toEqual([]);
  });

  test('hover(undefined) (the pointer left) cancels the picking under way', async () => {
    const { map, engine } = await create();
    const found = mock(() => {});

    map.on('hoverfeature', found);
    map.hover([1, 1]);
    frames.run();
    engine.polls = [hit];
    map.hover(undefined);
    frames.flush();
    expect(engine.args('pollPick')).toEqual([]);
    expect(found).not.toHaveBeenCalled();
  });

  test('a mouse leaving the canvas ends the hover and sends leave', async () => {
    const { map, engine } = await create();
    const leave = mock(() => {});

    map.on('leave', leave);
    map.on('hoverfeature', () => {});
    map.hover([1, 1]);
    frames.run();
    canvasOf(map).dispatch('pointerleave', { pointerType: 'mouse' });
    expect(leave).toHaveBeenCalledTimes(1);
    frames.flush();
    expect(engine.args('pollPick')).toEqual([]);
  });

  test('destroy cancels the picking under way', async () => {
    const { map, engine } = await create();

    map.on('hoverfeature', () => {});
    map.hover([1, 1]);
    frames.run();
    map.destroy();
    frames.flush();
    expect(engine.args('pollPick')).toEqual([]);
  });
});

describe('gestures', () => {
  const drag = (map: Map, button: number) => {
    const canvas = canvasOf(map);
    const at = (clientX: number) => ({
      pointerId: 1,
      pointerType: 'mouse',
      button,
      clientX,
      clientY: 100,
      timeStamp: 0,
    });

    canvas.dispatch('pointerdown', at(100));
    canvas.dispatch('pointermove', at(160));
    canvas.dispatch('pointerup', at(160));
  };

  test('a gesture turned off leaves the map where it is: a drag, a turn, the wheel (the page scrolls)', async () => {
    const { map, engine, container } = await create({ gestures: { dragPan: false } });

    drag(map, 0);
    expect(engine.args('pan').length).toBe(0);
    drag(map, 2);
    expect(engine.args('rotate').length).toBe(1);

    map.setGestures({ dragPan: true, dragRotate: false, scrollZoom: false });
    drag(map, 2);
    expect(engine.args('rotate').length).toBe(1);
    drag(map, 0);
    expect(engine.args('pan').length).toBe(1);

    const prevented = mock(() => undefined);

    container.dispatch('wheel', { deltaY: -100, deltaMode: 0, clientX: 10, clientY: 10, preventDefault: prevented });
    expect(prevented).not.toHaveBeenCalled();
  });

  test('a turn at its speed', async () => {
    const { map, engine } = await create({ gestures: { rotateSpeed: 2 } });

    drag(map, 2);
    // 60 pixels at 0.4° each, twice as fast
    expect(Number(engine.args('rotate')[0]?.[0])).toBeCloseTo(-48);
  });

  test('at street level W flies the eye forward while held, Shift faster, and stops at its release', async () => {
    const { map, container } = await create();

    map.setFirstPerson({ lonLat: [2.35, 48.85], bearing: 0, height: 2 });
    container.dispatch('keydown', { key: 'w', code: 'KeyW', shiftKey: false, target: container });
    frames.flush(3);

    const north = (map.getFirstPerson()?.lonLat[1] ?? 0) - 48.85;

    // Northward (bearing 0), a few frames at 10 m/s
    expect(north).toBeGreaterThan(0);
    expect(map.getFirstPerson()?.lonLat[0]).toBeCloseTo(2.35, 9);
    container.dispatch('keyup', { key: 'w', code: 'KeyW', shiftKey: false });
    frames.flush();

    const stopped = map.getFirstPerson()?.lonLat[1];

    frames.flush();
    expect(map.getFirstPerson()?.lonLat[1]).toBe(stopped);
    // Up with E, never under the ground with Q
    container.dispatch('keydown', { key: 'q', code: 'KeyQ', shiftKey: false, target: container });
    frames.flush(50);
    container.dispatch('keyup', { key: 'q', code: 'KeyQ', shiftKey: false });
    expect(map.getFirstPerson()?.height).toBeGreaterThanOrEqual(0.5);
  });
});
