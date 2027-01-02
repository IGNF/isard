/** The map's engine: loaded once per page, refused without WebGPU, lost and made again, the sun it is given, destroyed */
import { describe, expect, mock, test } from 'bun:test';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Feature } from '../../src/data/features.ts';
import type { Tiles3dStyle } from '../../src/generated/types.ts';
import type { TaskHost } from '../../src/generated/wasm/isard_webgpu.js';
import type { FlowOptions } from '../../src/generated/weather/flow.ts';
import { type FakeEngine, FakeResizeObserver, ifcWasm, taskOutput, tiles3dWasm, wasm } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { frames, downloads, fetchMock, gpu, create, loseDevice, restoreDevice } = await mapHarness();
const { TaskPool } = await import('../../src/decoding/task-pool.ts');

/** A model task's input: its file's URL */
const modelInput = (url: string) => new TextEncoder().encode(url);

describe('loading the engine', () => {
  // First in the file: a successful load is kept for the page
  test('a failed download is reported with its status, and tried again by the next map', async () => {
    // The decoding worker's tests call init too (the module mock is shared)
    const inits = wasm.init.mock.calls.length;

    downloads.status = 404;
    await expect(create({ webgpuWasmUrl: 'engine.wasm' })).rejects.toThrow(
      'isard: failed to load the engine from engine.wasm: 404',
    );
    downloads.status = 200;

    const { map } = await create({ webgpuWasmUrl: 'engine.wasm' });

    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(wasm.init.mock.calls.length - inits).toBe(1);
    expect(wasm.init.mock.calls.at(-1)?.[0]).toMatchObject({ module_or_path: expect.any(WebAssembly.Module) });
    // Compiled once per page
    await create({ webgpuWasmUrl: 'engine.wasm' });
    expect(fetchMock).toHaveBeenCalledTimes(2);
    map.destroy();
  });

  test('a browser without WebGPU, or giving no adapter: refused at once, the engine not downloaded', async () => {
    const fetches = fetchMock.mock.calls.length;

    gpu.adapter = null;
    try {
      await expect(create()).rejects.toThrow('isard: WebGPU is not available: this browser gave no GPU adapter');
      Object.defineProperty(navigator, 'gpu', { configurable: true, value: undefined });
      await expect(create()).rejects.toThrow('isard: WebGPU is not available: this browser has none');
    } finally {
      gpu.adapter = {};
      Object.defineProperty(navigator, 'gpu', { configurable: true, value: gpu });
    }
    expect(fetchMock.mock.calls.length).toBe(fetches);
  });

  test("an adapter refused by a rejection: the browser's reason kept as the error's cause", async () => {
    const reason = new Error('adapter blocked by policy');
    const requestAdapter = gpu.requestAdapter;

    gpu.requestAdapter = () => Promise.reject(reason);
    try {
      const error: unknown = await create().catch((e: unknown) => e);

      expect(String(error)).toContain('isard: WebGPU is not available: this browser gave no GPU adapter');
      expect((error as Error).cause).toBe(reason);
    } finally {
      gpu.requestAdapter = requestAdapter;
    }
  });

  test("without workers a model layer gets its file decoded in the page, with the workers' job", async () => {
    const { engine } = await create({ workers: false });
    const host = engine.last('setTasks')?.[0] as TaskHost;

    tiles3dWasm.runModelTask.mockImplementationOnce(async () => taskOutput(3n));
    host.start('glb', 7, modelInput('https://example.org/model.glb'), undefined, false);
    for (let i = 0; i < 100 && !engine.last('taskArrived'); i += 1) await new Promise((r) => setTimeout(r, 0));
    expect(engine.last('taskArrived')).toEqual(['glb', 7, BigUint64Array.of(3n), [], true]);
    expect(engine.args('taskFailed')).toEqual([]);
  });

  test('without workers two maps starting a task of the same number each get their own model', async () => {
    const maps = [await create({ workers: false }), await create({ workers: false })];
    const hosts = maps.map(({ engine }) => engine.last('setTasks')?.[0] as TaskHost);

    tiles3dWasm.runModelTask
      .mockImplementationOnce(async () => taskOutput(1n))
      .mockImplementationOnce(async () => taskOutput(2n));
    hosts.forEach((host, i) => {
      host.start('glb', 5, modelInput(`https://example.org/${i}.glb`), undefined, false);
    });
    for (let i = 0; i < 100 && maps.some(({ engine }) => !engine.last('taskArrived')); i += 1) {
      await new Promise((r) => setTimeout(r, 0));
    }
    expect(maps.map(({ engine }) => engine.last('taskArrived')?.[2])).toEqual([
      BigUint64Array.of(1n),
      BigUint64Array.of(2n),
    ]);
  });

  test('a model task cancelled (its layer removed, or the engine freed) hands nothing back', async () => {
    const { engine } = await create({ workers: false });
    const host = engine.last('setTasks')?.[0] as TaskHost;
    let decoded = false;

    // Cancelled while its file is decoded: the decoded model arrives all the same
    tiles3dWasm.runModelTask.mockImplementationOnce(async () => {
      host.cancel('glb', 3);
      decoded = true;

      return taskOutput(0n);
    });
    host.start('glb', 3, modelInput('https://example.org/gone.glb'), undefined, false);
    for (let i = 0; i < 100 && !decoded; i += 1) await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
    expect(decoded).toBe(true);
    expect(engine.args('taskArrived')).toEqual([]);
    expect(engine.args('taskFailed')).toEqual([]);
  });

  test("without workers an IFC model arrives storey by storey, its elements' properties read from its file until the engine forgets it", async () => {
    // A web-ifc stand-in: one empty geometry for each product asked for
    const folder = mkdtempSync(join(tmpdir(), 'web-ifc-'));
    const url = 'https://example.org/house.ifc';

    writeFileSync(
      join(folder, 'web-ifc-api.js'),
      'export class IfcAPI { constructor() { return globalThis.__webIfc; } }\n',
    );
    const mesh = (expressID: number) => ({
      expressID,
      geometries: { size: () => 1, get: () => ({ geometryExpressID: 9, flatTransformation: [], color: {} }) },
    });
    const sizes = ['GetVertexData', 'GetVertexDataSize', 'GetIndexData', 'GetIndexDataSize'];

    (globalThis as { __webIfc?: unknown }).__webIfc = {
      SetWasmPath: mock(() => undefined),
      Init: mock(async () => undefined),
      OpenModel: mock(() => 1),
      CloseModel: mock(() => undefined),
      StreamMeshes: mock((_model: number, ids: number[], callback: (mesh: unknown) => void) => {
        ids.map(mesh).forEach(callback);
      }),
      GetGeometry: mock(() => ({
        ...Object.fromEntries(sizes.map((name) => [name, () => 0])),
        delete: () => undefined,
      })),
      GetVertexArray: mock(() => new Float32Array()),
      GetIndexArray: mock(() => new Uint32Array()),
      GetCoordinationMatrix: mock(() => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    };
    ifcWasm.storeys = [[5], [6]];
    ifcWasm.free.mockClear();

    const { modelFile } = await import('../../src/city/model-numbers.ts');

    modelFile({ url, format: 'ifc', webIfc: `file://${folder}/` });

    const { map, engine } = await create({ workers: false });
    const host = engine.last('setTasks')?.[0] as TaskHost;
    // The map's engines, private: read as the test's own
    const { engines } = map as unknown as {
      engines: { ifcProperties: (layer: number, element: number) => Promise<unknown> };
    };

    host.start('ifc', 8, modelInput(url), undefined, false);
    for (let i = 0; i < 100 && engine.args('taskArrived').length < 2; i += 1) {
      await new Promise((r) => setTimeout(r, 0));
    }
    expect(engine.args('taskArrived')).toEqual([
      ['ifc', 8, new BigUint64Array(2), { storey: 0, summary: '{"storeys":[],"elements":[]}' }, false],
      ['ifc', 8, new BigUint64Array(2), { storey: 1 }, true],
    ]);
    expect(await engines.ifcProperties(8, 3)).toEqual({ Attributes: { Name: 'element 3' } });
    expect(await engines.ifcProperties(9, 3)).toEqual({});
    host.forget('ifc', 8);
    for (let i = 0; i < 100 && ifcWasm.free.mock.calls.length === 0; i += 1) await new Promise((r) => setTimeout(r, 0));
    expect(ifcWasm.free).toHaveBeenCalledTimes(1);
    expect(await engines.ifcProperties(8, 3)).toEqual({});
    map.destroy();
  });

  test('decoding workers: a tile loader given to the engine unless turned off, its task host always', async () => {
    const off = await create({ workers: false });

    expect(off.engine.args('setTileLoader')).toEqual([]);
    // The engine's tasks run in the page instead
    expect(off.engine.last('setTasks')?.[0]).toMatchObject({
      start: expect.any(Function),
      cancel: expect.any(Function),
    });

    // The engine's 3D Tiles decoded in the workers
    const on = await create({ workers: 2 });

    expect(on.engine.last('setTileLoader')?.[0]).toBeInstanceOf(TaskPool);
    // The engine's tasks on the same workers, through its `Tasks`
    expect(on.engine.last('setTasks')?.[0]).toMatchObject({
      start: expect.any(Function),
      cancel: expect.any(Function),
    });

    const none = await create({ workers: 0 });

    expect(none.engine.args('setTileLoader')).toEqual([]);
  });
});

describe('device loss', () => {
  test('nothing is drawn while lost; a new engine gets the settings, the camera and the layers back', async () => {
    const { map, engine } = await create({ maxPitch: 50, projection: 'mercator', body: 'moon' });
    const line = map.addLines({
      data: { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} },
    });

    map.setMinZoom(3);
    map.setCamera({ center: [7, 8], zoom: 9 });
    frames.flush();
    await loseDevice(map);

    const renders = engine.args('render').length;

    map.requestRender();
    frames.flush();
    expect(engine.args('render').length).toBe(renders);
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh).not.toBe(engine);
    expect(engine.freed).toBe(true);
    expect(fresh.calls[0]).toEqual(['setBody', ['moon']]);
    expect(fresh.last('setZoomRange')).toEqual([3, 22]);
    expect(fresh.last('setMaxPitch')).toEqual([50]);
    expect(fresh.last('setProjection')?.[0]).toBe(false);
    expect(map.getCamera()).toMatchObject({ center: [7, 8], zoom: 9 });
    expect(fresh.args('addLines').length + fresh.args('addCircles').length).toBe(1);
    expect(line.id).toBeGreaterThan(0);
  });

  test("a layer that fails on a device still there: the error is the caller's", async () => {
    const { map, engine } = await create();

    engine.failing.add('addCircles');
    expect(() =>
      map.addCircles({ data: { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} } }),
    ).toThrow('addCircles failed');
  });

  test('the engine freed as soon as the device is lost: updates meanwhile reach no engine, the next one has them', async () => {
    const { map, engine } = await create();
    const point = (lon: number): Feature => ({
      type: 'Feature',
      geometry: { type: 'Point', coordinates: [lon, 0] },
      properties: {},
    });
    const circles = map.addCircles({ data: point(0) });

    await loseDevice(map);
    // Its GPU objects gone with the device
    expect(engine.freed).toBe(true);

    const calls = engine.calls.length;

    // On the lost device, an upload would fail: none is tried
    expect(() => circles.setData(point(1))).not.toThrow();
    map.setCamera({ center: [5, 6], zoom: 7 });
    expect(engine.calls.length).toBe(calls);
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh).not.toBe(engine);
    expect(fresh.args('addCircles').length).toBe(1);
    expect(map.getCamera()).toMatchObject({ center: [5, 6], zoom: 7 });
  });

  test('while the device is lost, a wrong style is refused at once, the layer keeping the one before', async () => {
    const { map } = await create();
    const wrong = 'nocolor';
    const net = { nodes: new Float64Array([0, 0, 1, 1]), edges: new Uint32Array([0, 1]) };
    const field = { width: 2, height: 2, bounds: [0, 0, 1, 1], u: new Float32Array(4), v: new Float32Array(4) };
    const fields = field as unknown as FlowOptions['fields'];
    const tiles = map.addTiles3d({ url: 't.json', color: 'red' });
    const cloud = map.addPointCloud({ url: 'c.copc.laz' });
    const network = map.addNetwork(net);
    const flow = map.addFlow({ fields });

    await loseDevice(map);
    expect(() => tiles.setStyle({ color: wrong })).toThrow('isard: color: "nocolor" is not a CSS color');
    expect(tiles.getStyle().color).toBe('red');
    expect(() => tiles.setStyle({ opacity: 0.5 })).not.toThrow();
    expect(() => cloud.setStyle({ elevationRamp: [[0, wrong]] })).toThrow('elevationRamp: "nocolor"');
    expect(() => network.setStyle({ unreachedColor: wrong })).toThrow('unreachedColor: "nocolor"');
    expect(() => flow.setStyle({ colors: [[0, wrong]] })).toThrow('colors: "nocolor"');
    expect(() => map.addTiles3d({ url: 't.json', color: wrong })).toThrow('color: "nocolor"');
    expect(() => map.addPointCloud({ url: 'c.copc.laz', elevationRamp: [[0, wrong]] })).toThrow('"nocolor"');
    expect(() => map.addNetwork({ ...net, unreachedColor: wrong })).toThrow('"nocolor"');
    expect(() => map.addFlow({ fields, colors: [[0, wrong]] })).toThrow('"nocolor"');

    // Added meanwhile, they refuse it too
    const colors: [number, string][] = [[0, wrong]];

    expect(() => map.addTiles3d({ url: 'late.json' }).setStyle({ color: wrong })).toThrow('"nocolor"');
    expect(() => map.addPointCloud({ url: 'd.copc.laz' }).setStyle({ elevationRamp: colors })).toThrow('"nocolor"');
    expect(() => map.addNetwork(net).setStyle({ unreachedColor: wrong })).toThrow('"nocolor"');
    expect(() => map.addFlow({ fields }).setStyle({ colors })).toThrow('"nocolor"');
    expect(() => map.addStreetWind({ styleUrl: 'wind.json' }).setStyle({ colors })).toThrow('"nocolor"');
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh.args('addTiles3d').length).toBe(2);
    expect(fresh.args('setTiles3dStyle')[0]).toMatchObject([
      tiles.id,
      { color: 'red', opacity: 0.5 },
      // Coarser once the device was lost
      map.quality.errorScale,
    ]);
    expect(map.quality.errorScale).toBeGreaterThan(1);
  });

  test('a style the page spoiled by itself does not keep the map from coming back', async () => {
    const { map } = await create();
    const tiles = map.addTiles3d({ url: 't.json', color: 'red' });
    const circles = map.addCircles({ data: { type: 'FeatureCollection', features: [] } });
    // Not through `setStyle`, which would refuse it
    Object.assign(tiles.getStyle(), { color: 'nocolor' });
    await loseDevice(map);
    await restoreDevice();

    expect((map.engine as unknown as FakeEngine).args('addCircles').length).toBe(1);
    expect(circles.id).toBeGreaterThan(0);
  });

  test('a map destroyed refuses no style: its layers do nothing', async () => {
    const { map } = await create();
    const cloud = map.addPointCloud({ url: 'c.copc.laz' });

    map.destroy();
    expect(() => cloud.setStyle({ elevationRamp: [[0, 'nocolor']] })).not.toThrow();

    const { map: lost } = await create();
    const other = lost.addPointCloud({ url: 'c.copc.laz' });

    await loseDevice(lost);
    lost.destroy();
    expect(() => other.setStyle({ elevationRamp: [[0, 'nocolor']] })).not.toThrow();
  });

  test('a 3D Tiles error given undefined or null is the default, left to the engine', async () => {
    const { map, engine } = await create();
    const tiles = map.addTiles3d({ url: 't.json', maxScreenSpaceError: 4 });

    for (const maxScreenSpaceError of [undefined, null]) {
      tiles.setStyle({ maxScreenSpaceError } as unknown as Partial<Tiles3dStyle>);

      const [, style, errorScale] = engine.last('setTiles3dStyle') ?? [];

      expect(style).toMatchObject({ maxScreenSpaceError: undefined });
      expect(errorScale).toBe(1);
    }
  });
});

describe('a map without its engine', () => {
  test("the geoid's height is known while the GPU is lost and once the map is destroyed", async () => {
    const { map } = await create();
    // A point of tests/fixtures/geoid.json, PROJ's height there (metres)
    const height = () => map.geoidHeight([2.35, 48.85]);

    expect(height()).toBeCloseTo(43.7955, 1);
    await loseDevice(map);
    expect(height()).toBeCloseTo(43.7955, 1);
    await restoreDevice();
    map.destroy();
    expect(height()).toBeCloseTo(43.7955, 1);
  });

  test('no scale, no counters and no relief to read, as before the engine is there', async () => {
    const { map } = await create();
    const answers = () => [map.metersPerPixel(), map.stats(), map.elevationAt([2.35, 48.85])];

    await loseDevice(map);
    expect(answers()).toEqual([undefined, [], undefined]);
    map.destroy();
    expect(answers()).toEqual([undefined, [], undefined]);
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
    await loseDevice(map);
    await restoreDevice();
    // The new engine lighter after the loss: the low quality, without the sun's shadows
    expect((map.engine as unknown as FakeEngine).last('setSun')).toEqual([270, 10, 0, 0]);
    map.setQuality('high');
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

  test('its settings, its time and its layers then do nothing; what adds a layer or an effect says why not', async () => {
    const { map } = await create({ time: 1000, quality: 'medium' });
    const line = map.addLines({ data: [] });
    const other = map.addLines({ data: [] });

    map.destroy();
    map.setTime(5000);
    map.setClock({ speed: 2 });
    map.play();
    map.pause();
    map.setSun({ azimuth: 180, altitude: 30 });
    map.setQuality('low');
    map.setBasemap('none');
    map.setTerrain(true);
    map.setGestures({ dragPan: false });
    line.moveBefore(other);
    line.setStyle({ width: 3 });
    expect(map.getTime().getTime()).toBe(1000);
    expect(map.isPlaying()).toBe(false);
    expect(map.getClock().speed).toBe(1);
    expect(map.getQuality()).toBe('medium');
    expect(() => map.addLines({ data: [] })).toThrow('isard: the map was destroyed');
    expect(() => map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' })).toThrow('the map was destroyed');
    expect(() => map.addEffect({ wgsl: '' })).toThrow('the map was destroyed');
  });

  for (const event of ['move', 'render', 'resize', 'time', 'quality'] as const) {
    test(`called by a '${event}' listener: what follows it there goes on without an error`, async () => {
      const { map } = await create({ sun: { clock: true } });
      const page = map as unknown as { resize(): void };

      frames.flush();
      map.on(event, () => map.destroy());
      expect(() => {
        map.setCamera({ zoom: 7 });
        frames.flush();
        frames.flush();
        page.resize();
        map.setTime(5000);
        map.setQuality('low');
      }).not.toThrow();
      expect(() => map.addLines({ data: [] })).toThrow('the map was destroyed');
    });
  }
});

test('an immersive session whose GPU is lost while it starts ends', async () => {
  const previous = Reflect.get(navigator, 'xr');
  const left: (() => void)[] = [];
  let ends = 0;
  let accept: (session: unknown) => void = () => undefined;
  const session = {
    inputSources: [],
    addEventListener: (type: string, listener: () => void) => {
      if (type === 'end') left.push(listener);
    },
    requestReferenceSpace: async () => 'floor',
    requestAnimationFrame: () => 0,
    updateRenderState: () => undefined,
    end: async () => {
      ends++;
      for (const listener of left) listener();
    },
  };

  Object.defineProperty(navigator, 'xr', {
    configurable: true,
    value: { isSessionSupported: async () => true, requestSession: () => new Promise((resolve) => (accept = resolve)) },
  });
  Reflect.set(
    globalThis,
    'XRGPUBinding',
    class {
      getPreferredColorFormat = () => 'rgba8unorm';
      createProjectionLayer = () => ({});
    },
  );

  try {
    const { map } = await create();
    const engine = map.engine as unknown as FakeEngine;

    Object.assign(engine, { renderXrTexture: () => false, endXr: () => undefined, gpuDevice: () => ({}) });
    const entered = map.enterXR('immersive-vr').catch((error: unknown) => error);

    await loseDevice(map);
    accept(session);
    await entered;
    expect(ends).toBe(1);
    await restoreDevice();
    map.destroy();
  } finally {
    Object.defineProperty(navigator, 'xr', { configurable: true, value: previous });
    Reflect.deleteProperty(globalThis, 'XRGPUBinding');
  }
});
