/** The map's events: listeners, the camera's moves, idle, frames asked for */
import { describe, expect, mock, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, reported, create } = await mapHarness();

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
