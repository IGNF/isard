/** The map's engine: loaded once per page (WebGPU or its WebGL2 fallback), lost and made again, the sun it is given, destroyed */
import { describe, expect, mock, test } from 'bun:test';
import type { Feature } from '../../src/data/features.ts';
import { type FakeEngine, FakeResizeObserver, wasm } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, downloads, fetchMock, create, canvasOf, restoreContext } = await mapHarness();
const { TileLoader } = await import('../../src/decoding/loader.ts');

describe('loading the engine', () => {
  // First in the file: a successful load is kept for the page
  test('a failed download is reported with its status, and tried again by the next map', async () => {
    // The decoding worker's tests call init too (the module mock is shared)
    const inits = wasm.init.mock.calls.length;

    downloads.status = 404;
    // No WebGPU here: its WebGL2 fallback
    await expect(create({ webgl2WasmUrl: 'engine.wasm' })).rejects.toThrow(
      'isard: failed to load the engine from engine.wasm: 404',
    );
    downloads.status = 200;

    const { map } = await create({ webgl2WasmUrl: 'engine.wasm' });

    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(wasm.init.mock.calls.length - inits).toBe(1);
    expect(wasm.init.mock.calls.at(-1)?.[0]).toMatchObject({ module_or_path: expect.any(WebAssembly.Module) });
    // Compiled once per page
    await create({ webgl2WasmUrl: 'engine.wasm' });
    expect(fetchMock).toHaveBeenCalledTimes(2);
    map.destroy();
  });

  test('the engine on WebGPU if asked or the browser has it, else its WebGL2 fallback, each compiled once per page', async () => {
    // The fallback was compiled by the test above: not fetched again
    const urls = () => fetchMock.mock.calls.map(([url]) => String(url));
    const before = urls().length;

    await create({ renderer: 'webgpu', webgpuWasmUrl: 'gpu.wasm' });
    expect(urls().slice(before)).toEqual(['gpu.wasm']);
    await create({ renderer: 'webgpu', webgpuWasmUrl: 'gpu.wasm' });
    await create({ webgl2WasmUrl: 'unused.wasm' });
    expect(urls().slice(before)).toEqual(['gpu.wasm']);
  });

  test('decoding workers: a tile loader given to the engine, unless turned off', async () => {
    const off = await create({ workers: false });

    expect(off.engine.args('setTileLoader')).toEqual([]);

    // The engine's 3D Tiles decoded in the workers
    const on = await create({ workers: 2 });

    expect(on.engine.last('setTileLoader')?.[0]).toBeInstanceOf(TileLoader);

    const none = await create({ workers: 0 });

    expect(none.engine.args('setTileLoader')).toEqual([]);
  });
});

describe('context loss', () => {
  test('nothing is drawn while lost; a new engine gets the settings, the camera and the layers back', async () => {
    const { map, engine } = await create({ maxPitch: 50, projection: 'mercator', body: 'moon' });
    const line = map.addLines({
      data: { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} },
    });

    map.setMinZoom(3);
    map.setCamera({ center: [7, 8], zoom: 9 });
    frames.flush();
    canvasOf(map).dispatch('webglcontextlost');

    const renders = engine.args('render').length;

    map.requestRender();
    frames.flush();
    expect(engine.args('render').length).toBe(renders);
    await restoreContext(map);

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh).not.toBe(engine);
    expect(engine.freed).toBe(true);
    expect(fresh.calls[0]).toEqual(['setBody', [1737400, 0, undefined, -9200, 10800]]);
    expect(fresh.last('setZoomRange')).toEqual([3, 22]);
    expect(fresh.last('setMaxPitch')).toEqual([50]);
    expect(fresh.last('setGlobe')).toEqual([false]);
    expect(map.getCamera()).toMatchObject({ center: [7, 8], zoom: 9 });
    expect(fresh.args('addLines').length + fresh.args('addCircles').length).toBe(1);
    expect(line.id).toBeGreaterThan(0);
  });

  test('a layer added on a context lost before its event: kept, made on the next engine, nothing thrown', async () => {
    const { map, engine } = await create();

    canvasOf(map).gl.lost = true;
    engine.failing.add('addCircles');

    const circles = map.addCircles({
      data: { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} },
    });

    expect(circles.id).toBe(-1);
    canvasOf(map).dispatch('webglcontextlost');
    canvasOf(map).gl.lost = false;
    await restoreContext(map);
    expect((map.engine as unknown as FakeEngine).args('addCircles').length).toBe(1);
    expect(circles.id).toBeGreaterThan(0);
  });

  test("a layer that fails on a context still there: the error is the caller's", async () => {
    const { map, engine } = await create();

    engine.failing.add('addCircles');
    expect(() =>
      map.addCircles({ data: { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} } }),
    ).toThrow('addCircles failed');
  });

  test('the engine freed as soon as the context is lost: updates meanwhile reach no engine, the next one has them', async () => {
    const { map, engine } = await create();
    const point = (lon: number): Feature => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [lon, 0] },
      properties: {},
    });
    const circles = map.addCircles({ data: point(0) });

    canvasOf(map).dispatch('webglcontextlost');
    // Its GPU objects deleted on the lost context (silent there), not on the context restored
    expect(engine.freed).toBe(true);

    const calls = engine.calls.length;

    // On the lost context, an upload would fail: none is tried
    expect(() => circles.setData(point(1))).not.toThrow();
    map.setCamera({ center: [5, 6], zoom: 7 });
    expect(engine.calls.length).toBe(calls);
    await restoreContext(map);

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh).not.toBe(engine);
    expect(fresh.args('addCircles').length).toBe(1);
    expect(map.getCamera()).toMatchObject({ center: [5, 6], zoom: 7 });
  });
});

describe('the sun', () => {
  test('set at creation from a date over the center, by hand, removed; set again in a new engine', async () => {
    // Paris's solar noon at the summer solstice: due south, some 64.6° up
    const { map, engine } = await create({
      center: [2.35, 48.85],
      zoom: 15,
      sun: { date: new Date('2026-06-21T11:50:00Z') },
    });
    const [azimuth = 0, altitude = 0, opacity = 0] = (engine.last('setSun') ?? []) as number[];

    expect(Math.abs(azimuth - 180)).toBeLessThan(2);
    expect(altitude).toBeCloseTo(64.6, 0);
    expect(opacity).toBeCloseTo(0.35);
    map.setSun({ azimuth: 90, altitude: 20, opacity: 2 });
    expect(engine.last('setSun')).toEqual([90, 20, 1, 0]);
    map.setSun(undefined);
    expect(engine.last('setSun')?.[2]).toBe(0);
    map.setSun({ azimuth: 270, altitude: 10 });
    canvasOf(map).dispatch('webglcontextlost');
    await restoreContext(map);
    expect((map.engine as unknown as FakeEngine).last('setSun')).toEqual([270, 10, 0.35, 0]);
    // The sun set: the night fallen, the shadows gone; at dusk, half and half; or as the page says
    map.setSun({ azimuth: 300, altitude: -10 });
    expect((map.engine as unknown as FakeEngine).last('setSun')).toEqual([300, -10, 0, 1]);
    map.setSun({ azimuth: 300, altitude: 0 });
    expect((map.engine as unknown as FakeEngine).last('setSun')).toEqual([300, 0, 0.175, 0.5]);
    map.setSun({ azimuth: 300, altitude: 40, night: 0.8 });
    expect((map.engine as unknown as FakeEngine).last('setSun')?.[3]).toBe(0.8);
  });
});

describe('destroy', () => {
  test('frees the engine, leaves one that does nothing but keep the camera, and clears the DOM and listeners', async () => {
    const { map, engine, container } = await create({ center: [3, 4], zoom: 5 });
    const observers = FakeResizeObserver.instances.length;
    const move = mock(() => {});

    map.on('move', move);
    expect(container.className).toContain('isard-map');
    map.destroy();

    const renders = engine.args('render').length;

    expect(engine.freed).toBe(true);
    expect(container.children).toEqual([]);
    expect(container.className).not.toContain('isard-map');
    expect(FakeResizeObserver.instances[observers - 1]?.disconnected).toBe(true);
    // Late callers
    expect(map.getCamera()).toMatchObject({ center: [3, 4], zoom: 5 });
    expect(map.getBounds()).toEqual([-180, -85, 180, 85]);
    expect(() => map.setCamera({ zoom: 9 })).not.toThrow();
    map.requestRender();
    frames.flush();
    expect(engine.args('render').length).toBe(renders);
    map.emit('move', map.getCamera());
    expect(move).not.toHaveBeenCalled();
  });
});
