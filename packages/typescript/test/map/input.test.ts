/** The map under the fingers, the keys and the pointer: touch gestures, the keyboard, hover and picking */
import { describe, expect, mock, test } from 'bun:test';
import type { Feature } from '../../src/data/features.ts';
import type { PickResult } from '../../src/generated/wasm/isard_webgpu.js';
import type { Point } from '../../src/types.ts';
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

  test('three fingers moved together move the map by their move, not three times it', async () => {
    const { map, engine } = await create();
    const canvas = canvasOf(map);
    const send = (type: string, id: number, clientX: number) => {
      canvas.dispatch(type, { pointerId: id, pointerType: 'touch', button: 0, clientX, clientY: 0, timeStamp: 0 });
    };

    [1, 2, 3].forEach((id) => {
      send('pointerdown', id, id * 100);
    });
    [1, 2, 3].forEach((id) => {
      send('pointermove', id, id * 100 + 30);
    });

    const moved = engine.args('drag').map(([from, , to]) => Number(to) - Number(from));

    expect(moved).toEqual([10, 10, 10]);
  });

  test("two fingers hand each one's move to the engine's controls, with both moves since the gesture began", async () => {
    const { map, engine } = await create();

    twoFingers(
      map,
      [300, 400],
      [500, 400],
      [
        [
          [0, -8],
          [1, -8],
        ],
      ],
    );
    // Whether it is a tilt or a pinch, and what each does, is the engine's (isard_map::navigation::controls, tested
    // against the page's recording)
    expect(engine.args('twoFingers')).toEqual([
      [300, 400, 300, 392, 500, 400, 0, -8, 0, 0, 1],
      [500, 400, 501, 392, 300, 392, 1, -8, 0, -8, 1],
    ]);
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

  test('pickFeature: the data replaced before the answer, the feature that was under the point', async () => {
    const { map, engine } = await create();
    const plane = (name: string): Feature => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [2, 48] },
      properties: { name },
    });
    const planes = map.addCircles({ data: [plane('A'), plane('B')] });
    const pickThen = async (change: () => void) => {
      frames.flush();
      engine.polls = [{ ...hit, hit: { layer: planes.id, index: 0 } }];

      const picked = map.pickFeature([10, 20]);

      change();
      frames.run();

      return picked;
    };

    // The same number of features, in another order
    expect((await pickThen(() => planes.setData([plane('B'), plane('A')])))?.feature?.properties).toEqual({
      name: 'A',
    });

    // Another number: the layer has another id in the engine
    const found = await pickThen(() => planes.setData([plane('C')]));

    expect(found?.feature?.properties).toEqual({ name: 'B' });
    expect(found?.layer).toBe(planes);
    // The layer removed: nothing
    expect(await pickThen(() => planes.remove())).toBeUndefined();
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

  test('a pointer that never stops gets its answers: one request in flight, then one for the latest point', async () => {
    const { map, engine } = await create();
    const found = mock((_e: unknown) => {});
    const asked = () => engine.args('requestPick').map((args) => args.slice(0, 2));

    map.on('hoverfeature', found);
    map.hover([1, 1]);
    frames.run();
    // The GPU answers two frames later, the pointer moving at each
    engine.polls = [undefined, hit, undefined, hit];
    map.hover([2, 2]);
    frames.run();
    map.hover([3, 3]);
    expect(asked()).toEqual([[1, 1]]);
    frames.run();
    // Answered, the latest point drawn so far asked for; the one drawn since waits in its turn
    expect(found).toHaveBeenCalledTimes(1);
    frames.run();
    frames.run();
    expect(found).toHaveBeenCalledTimes(2);
    expect(asked()).toEqual([
      [1, 1],
      [2, 2],
      [3, 3],
    ]);
    // The poll alone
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
    expect(engine.args('drag').length).toBe(0);
    drag(map, 2);
    expect(engine.args('turn').length).toBe(1);

    map.setGestures({ dragPan: true, dragRotate: false, scrollZoom: false });
    drag(map, 2);
    expect(engine.args('turn').length).toBe(1);
    drag(map, 0);
    expect(engine.args('drag').length).toBe(1);

    const prevented = mock(() => undefined);

    container.dispatch('wheel', { deltaY: -100, deltaMode: 0, clientX: 10, clientY: 10, preventDefault: prevented });
    expect(prevented).not.toHaveBeenCalled();
  });

  test('a click still picks where the drag is turned off; a pan that was not one gives no speed to the map', async () => {
    const { map, engine } = await create({ gestures: { dragPan: false } });
    const clicks = mock(() => undefined);
    const at = { pointerId: 1, pointerType: 'mouse', button: 0, clientX: 100, clientY: 100, timeStamp: 0 };

    map.on('click', clicks);
    canvasOf(map).dispatch('pointerdown', at);
    canvasOf(map).dispatch('pointerup', at);
    expect(clicks).toHaveBeenCalledTimes(1);
    // Moved this time: no click, and no speed given to a map that did not follow
    drag(map, 0);
    expect(clicks).toHaveBeenCalledTimes(1);
    expect(engine.args('drag')).toEqual([]);
    expect(engine.args('release')).toEqual([]);
    // The same drag, turned on, gives its speed
    map.setGestures({ dragPan: true });
    drag(map, 0);
    expect(engine.args('release')).toHaveLength(1);
  });

  test('two fingers pinch where the drag of one is turned off', async () => {
    const { map, engine } = await create({ gestures: { dragPan: false } });
    const finger = (pointerId: number, clientX: number) => ({
      pointerId,
      pointerType: 'touch',
      button: 0,
      clientX,
      clientY: 400,
      timeStamp: 0,
    });

    canvasOf(map).dispatch('pointerdown', finger(0, 300));
    canvasOf(map).dispatch('pointerdown', finger(1, 500));
    canvasOf(map).dispatch('pointermove', finger(1, 540));
    expect(engine.args('twoFingers')).toHaveLength(1);
  });

  test('a turn at its speed', async () => {
    const { map, engine } = await create({ gestures: { rotateSpeed: 2 } });

    drag(map, 2);
    // 60 pixels, twice as fast: the engine turns it (`ROTATE_RATE`)
    expect(engine.args('turn')).toEqual([[60, 0, 2]]);
  });

  test("the street-level flight's keys handed to the engine, pressed and released, with Shift's state", async () => {
    const { container, engine } = await create();

    container.dispatch('keydown', { key: 'w', code: 'KeyW', shiftKey: false, target: container });
    container.dispatch('keyup', { key: 'W', code: 'KeyW', shiftKey: true });

    // How the eye flies is the engine's (isard_map::navigation::controls, tested against the page's recording)
    expect(engine.args('flyKey')).toEqual([
      ['KeyW', true, false, 1],
      ['KeyW', false, true, 1],
    ]);
  });
});
