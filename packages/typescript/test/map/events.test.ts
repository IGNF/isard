/** The map's events: listeners, the camera's moves, idle, frames asked for */
import { describe, expect, mock, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, reported, create, canvasOf } = await mapHarness();

describe('events', () => {
  test('on returns the function that stops listening', async () => {
    const { map } = await create();
    const seen: number[] = [];
    const off = map.on('render', ({ ms }) => seen.push(ms));

    map.emit('render', { ms: 1 });
    off();
    map.emit('render', { ms: 2 });
    expect(seen).toEqual([1]);
    // Twice is harmless, and other listeners stay
    off();

    const other = mock(() => {});

    map.on('render', other);
    map.emit('render', { ms: 3 });
    expect(other).toHaveBeenCalledTimes(1);
    expect(seen).toEqual([1]);
  });

  test('an event the map does not have, or a listener that is none, is refused at the call', async () => {
    const { map } = await create();
    const on = map.on.bind(map) as unknown as (...args: unknown[]) => void;

    expect(() => on('load', () => {})).toThrow('once GeoMap.create resolves');
    expect(() => on('mousemove', () => {})).toThrow("'hover'");
    expect(() => on('nothing', () => {})).toThrow("no event 'nothing'");
    expect(() => on('click', 'my-layer', () => {})).toThrow('needs a function');
  });

  test('a canvas without a size (its container hidden) is given one CSS pixel, which the GPU takes', async () => {
    const { map } = await create();
    const canvas = canvasOf(map);

    const resize = (width: number, height: number) => {
      canvas.clientWidth = width;
      canvas.clientHeight = height;
      (map as unknown as { resize(): void }).resize();

      return [canvas.width, canvas.height];
    };

    // At the page's pixel ratio of 2, the engine's own size, or its depth and its color would not match
    expect(resize(0, 0)).toEqual([2, 2]);
    expect(resize(300, 0)).toEqual([600, 2]);

    const ratio = window.devicePixelRatio;

    // A page zoomed out: less than half a pixel is one still
    window.devicePixelRatio = 0.25;
    try {
      expect(resize(0, 0)).toEqual([1, 1]);
    } finally {
      window.devicePixelRatio = ratio;
    }
  });

  test('a listener that throws is reported and does not stop the others', async () => {
    const { map } = await create();
    const error = new Error('listener');
    const after = mock(() => {});

    map.on('idle', () => {
      throw error;
    });
    map.on('idle', after);
    map.emit('idle', {});
    expect(after).toHaveBeenCalledTimes(1);
    expect(reported).toEqual([error]);
  });

  test('a map destroyed by a listener tells the event to none of the next ones', async () => {
    const { map } = await create();
    const after = mock(() => {});

    map.on('idle', () => map.destroy());
    map.on('idle', after);
    map.emit('idle', {});
    expect(after).not.toHaveBeenCalled();
  });

  test('a listener added while its event is told waits for the next one', async () => {
    const { map } = await create();
    const added = mock(() => {});

    map.on('click', () => map.on('click', added));
    map.emit('click', { point: [0, 0], lonLat: undefined });
    expect(added).not.toHaveBeenCalled();
    map.emit('click', { point: [0, 0], lonLat: undefined });
    expect(added).toHaveBeenCalledTimes(1);
  });

  test("a layer added by an 'idle' listener is ready once drawn, not in that same 'idle'", async () => {
    const { map } = await create();
    const ready = mock(() => {});

    frames.flush();

    const off = map.on('idle', () => {
      off();
      map.addLines({ data: { type: 'FeatureCollection', features: [] } }).ready.then(ready);
    });

    // An idle map tells 'idle' again for who waits for it
    void map.whenIdle();
    frames.run();
    await Promise.resolve();
    await Promise.resolve();
    expect(ready).not.toHaveBeenCalled();
    frames.flush();
    await Promise.resolve();
    await Promise.resolve();
    expect(ready).toHaveBeenCalledTimes(1);
  });

  (['movestart', 'move', 'moveend', 'render'] as const).forEach((type) => {
    test(`what a '${type}' listener changes is drawn by one more frame, 'idle' told once after it`, async () => {
      const { map, engine } = await create();

      frames.flush();
      map.setCamera({ zoom: 5 });
      map.requestRender();

      const told: string[] = [];
      const drawn = () => engine.args('render').length;
      const change = { drawnBefore: 0 };
      const off = map.on(type, () => {
        off();
        change.drawnBefore = drawn();
        map.requestRender();
        told.push('changed');
      });

      map.on('idle', () => told.push('idle'));
      while (change.drawnBefore === 0 && frames.pending > 0) frames.run();
      expect(frames.pending).toBe(1);
      expect(told).toEqual(['changed']);
      frames.flush();
      expect(drawn()).toBeGreaterThan(change.drawnBefore);
      expect(told).toEqual(['changed', 'idle']);
      expect(frames.pending).toBe(0);
    });
  });

  test("a flight started by a 'moveend' listener goes on: a tour", async () => {
    const { map, engine } = await create();

    frames.flush();
    map.setCamera({ zoom: 5 });
    map.requestRender();

    const off = map.on('moveend', () => {
      off();
      // What the engine does for `flyTo`: its flight set, a frame asked for
      engine.flight = true;
      map.requestRender();
    });

    // The move, its end, then the flight's frames
    for (let i = 0; i < 5; i += 1) frames.run();
    expect(frames.pending).toBe(1);
    engine.flight = false;
    frames.flush();
    expect(frames.pending).toBe(0);
  });

  test("a map whose listener sets the same thing at each 'render' draws it once, then rests", async () => {
    const { map, engine } = await create();
    const layer = map.addLines({ data: { type: 'FeatureCollection', features: [] } });
    const idle = mock(() => {});

    frames.flush();
    map.on('render', () => layer.setStyle({ opacity: 0.5 }));
    map.on('idle', idle);

    const before = engine.args('render').length;

    map.requestRender();
    frames.flush();
    // The frame asked for, then the one that shows the opacity
    expect(engine.args('render').length).toBe(before + 2);
    expect(frames.pending).toBe(0);
    expect(idle).toHaveBeenCalledTimes(1);
  });

  test("a map asked for a frame at each 'render' draws without end, as MapLibre's", async () => {
    const { map } = await create();
    const off = map.on('render', () => map.requestRender());

    map.requestRender();
    frames.flush(20);
    expect(frames.pending).toBe(1);
    off();
    frames.flush();
    expect(frames.pending).toBe(0);
  });

  test('movestart, move and moveend around a camera change; idle once settled', async () => {
    const { map } = await create();
    const seen: string[] = [];

    (['movestart', 'move', 'moveend', 'idle'] as const).forEach((type) => {
      map.on(type, () => seen.push(type));
    });
    map.setCamera({ zoom: 5 });
    frames.flush();
    expect(seen).toEqual(['movestart', 'move', 'moveend', 'idle']);
    // Nothing changed: no event
    seen.length = 0;
    map.requestRender();
    frames.flush();
    expect(seen).toEqual([]);
  });

  test('whenIdle on a map already idle: resolved by the next frame, as is the ready of a layer added then', async () => {
    const { map } = await create();
    const done = mock(() => {});

    map.setCamera({ zoom: 5 });
    frames.flush();
    map.whenIdle().then(done);
    frames.flush();
    await Promise.resolve();
    expect(done).toHaveBeenCalledTimes(1);

    const lines = map.addLines({ data: { type: 'FeatureCollection', features: [] } });
    const ready = mock(() => {});

    lines.ready.then(ready);
    // The layer's ready waits for an idle frame (a microtask later)
    await Promise.resolve();
    frames.flush();
    await Promise.resolve();
    await Promise.resolve();
    expect(ready).toHaveBeenCalledTimes(1);
  });

  test('no idle while tiles load', async () => {
    const { map, engine } = await create();
    const idle = mock(() => {});

    map.on('idle', idle);
    engine.loading = true;
    map.requestRender();
    frames.flush();
    expect(idle).not.toHaveBeenCalled();
    engine.loading = false;
    map.requestRender();
    frames.flush();
    expect(idle).toHaveBeenCalledTimes(1);
  });

  test('not idle while the work it waits on goes on (the vector tiles cut in the workers): idle once it is done', async () => {
    const { map } = await create();
    const idle = mock(() => {});
    const work: { done?: () => void } = {};

    map.on('idle', idle);
    map.track(
      new Promise<void>((resolve) => {
        work.done = resolve;
      }),
    );
    map.requestRender();
    frames.flush();
    expect(idle).not.toHaveBeenCalled();
    work.done?.();
    await Promise.resolve();
    await Promise.resolve();
    frames.flush();
    expect(idle).toHaveBeenCalledTimes(1);
  });

  test('requestRender coalesces into one frame', async () => {
    const { map, engine } = await create();
    const before = engine.args('render').length;

    map.requestRender();
    map.requestRender();
    map.requestRender();
    expect(frames.pending).toBe(1);
    frames.flush();
    expect(engine.args('render').length).toBe(before + 1);
  });

  test('a frame that throws does not stop the next ones', async () => {
    const { map, engine } = await create();
    const drawn = mock(() => {});

    frames.flush();
    map.on('render', drawn);

    const before = engine.args('render').length;

    engine.failing.add('render');
    map.requestRender();
    expect(() => frames.run()).toThrow('engine: render failed');
    expect(drawn).not.toHaveBeenCalled();
    engine.failing.delete('render');
    // The frame that threw left nothing behind that keeps the next one from being asked for
    map.requestRender();
    expect(frames.pending).toBe(1);
    frames.flush();
    expect(engine.args('render').length).toBe(before + 2);
    expect(drawn).toHaveBeenCalledTimes(1);
  });
});
