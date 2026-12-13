/**
 * The map's engine replaced under its layers (the GPU lost and given back, a map destroyed meanwhile), and the 3D
 * layers on the engine on wgpu, which has them from the start
 */
import { beforeEach, describe, expect, mock, spyOn, test } from 'bun:test';
import type { Feature } from '../../src/data/features.ts';
import type { GeoMapOptions, MapEvents } from '../../src/types.ts';
import { FakeEngine, GpuFakeEngine } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const {
  frames,
  reported,
  fetchMock,
  GeoMap,
  forgetEngines,
  create: createMap,
  canvasOf,
  loseDevice,
  restoreDevice,
} = await mapHarness();

/** Downloads of an engine: the one on wgpu alone */
const engineFetches = () => fetchMock.mock.calls.filter(([url]) => String(url).includes('.wasm')).length;

/** Lets the pending promises and timers run (the engine instantiated, the map rebuilt in a task of its own) */
const settle = async (): Promise<void> => {
  for (let i = 0; i < 4; i += 1) await new Promise((resolve) => setTimeout(resolve, 1));
};

type Map = Awaited<ReturnType<typeof GeoMap.create>>;

// Each test starts with no engine loaded
beforeEach(forgetEngines);

const create = async (options: GeoMapOptions = {}): Promise<Map> => (await createMap(options)).map;

const engineOf = (map: Map) => map.engine as unknown as FakeEngine;
const point: Feature = { type: 'Feature', geometry: { type: 'Point', coordinates: [0, 0] }, properties: {} };
/** The layers created in an engine, in order */
const created = (engine: FakeEngine) =>
  engine.calls
    .filter(([name]) =>
      /^add(Lines|Circles|Fills|Tiles3d|Extrusions|Network|Raster|Models|CustomLayer|PointCloud)$/.test(name),
    )
    .map(([n]) => n);

describe('3D layers on the engine on wgpu: one module, 3D Tiles from the start (#146)', () => {
  test('a 3D Tiles layer is created at once, in order with the others; no other engine is downloaded', async () => {
    const map = await create({ maxPitch: 60 });
    const engine = engineOf(map);
    const below = map.addLines({ data: point });
    const tiles = map.addTiles3d({ url: 'city/tileset.json' });
    const above = map.addCircles({ data: point });

    expect(engine).toBeInstanceOf(GpuFakeEngine);
    expect(created(engine)).toEqual(['addLines', 'addTiles3d', 'addCircles']);
    expect([below.id, tiles.id, above.id].every((id) => id >= 0)).toBe(true);
    tiles.setStyle({ opacity: 0.5 });
    expect(engine.last('setTiles3dStyle')).toEqual([tiles.id, 16, 0.5, undefined, new Float32Array()]);
    await settle();
    expect(engineFetches()).toBe(1);
    expect(reported).toEqual([]);
  });

  test("refine: the box's tiles loaded first, resolved once they are all there; kept on a new engine, none after", async () => {
    const map = await create();
    const tiles = map.addTiles3d({ url: 'city/tileset.json' });
    const engine = engineOf(map);

    engine.focusPending = 3;

    let done = false;
    const refined = tiles.refine({ bounds: [2, 48, 3, 49], bottom: 40, top: 10 }).then(() => {
      done = true;
    });

    expect(engine.last('setTiles3dFocus')).toEqual([tiles.id, Float64Array.of(2, 48, 3, 49, 10, 40)]);
    await settle();
    expect(done).toBe(false);
    engine.focusPending = 0;
    await refined;

    // On a new engine, the same box
    await loseDevice(map);
    await restoreDevice();
    expect(engineOf(map).last('setTiles3dFocus')).toEqual([tiles.id, Float64Array.of(2, 48, 3, 49, 10, 40)]);
    await tiles.refine(undefined);
    expect(engineOf(map).last('setTiles3dFocus')).toEqual([tiles.id, new Float64Array()]);
  });

  test('refine set again before its tiles are there: the first resolved at once, the second once its own are', async () => {
    const map = await create();
    const tiles = map.addTiles3d({ url: 'city/tileset.json' });
    const engine = engineOf(map);
    const order: string[] = [];

    engine.focusPending = 3;

    const first = tiles.refine([2, 48, 3, 49]).then(() => order.push('first'));
    const second = tiles.refine([4, 45, 5, 46]).then(() => order.push('second'));

    await first;
    expect(order).toEqual(['first']);
    engine.focusPending = 0;
    await second;
    expect(order).toEqual(['first', 'second']);
  });

  test('refine past its timeout: rejected', async () => {
    const map = await create();
    const tiles = map.addTiles3d({ url: 'city/tileset.json' });

    engineOf(map).focusPending = undefined;
    await expect(tiles.refine([2, 48, 3, 49], { timeout: 0 })).rejects.toThrow(
      'Tiles3dLayer.refine() not done in 0 ms',
    );
  });

  test("bounds: the root's box once the tileset is read, as fitBounds takes it; rejected past its timeout", async () => {
    const map = await create();
    const tiles = map.addTiles3d({ url: 'city/tileset.json' });
    const engine = engineOf(map);
    const box = tiles.bounds();

    await settle();
    engine.tilesetBounds = Float64Array.of(2, 48, 3, 49, -10, 90);
    expect(await box).toEqual({ bounds: [2, 48, 3, 49], bottom: -10, top: 90 });
    engine.tilesetBounds = undefined;
    await expect(tiles.bounds({ timeout: 0 })).rejects.toThrow('Tiles3dLayer.bounds() not done in 0 ms');
  });

  test('coverage: the box sent at each asking, resolved with the ground boxes once its tilesets are read', async () => {
    const map = await create();
    const tiles = map.addTiles3d({ url: 'b3d/tileset.json' });
    const engine = engineOf(map);
    const covered = tiles.coverage([3.05, 50.6, 3.1, 50.65]);

    await settle();
    expect(engine.last('tiles3dCoverage')).toEqual([tiles.id, [3.05, 50.6, 3.1, 50.65]]);
    engine.tilesetCoverage = Float64Array.of(3, 50.5, 3.2, 50.7);
    expect(await covered).toEqual([3, 50.5, 3.2, 50.7]);
  });

  test('a device lost and given back: the 3D Tiles layer is created again with the others, in order', async () => {
    const map = await create();

    map.addLines({ data: point });

    const tiles = map.addTiles3d({ url: 'city/tileset.json' });

    map.addCircles({ data: point });
    await loseDevice(map);
    await restoreDevice();
    expect(created(engineOf(map))).toEqual(['addLines', 'addTiles3d', 'addCircles']);
    expect(tiles.id).toBeGreaterThanOrEqual(0);
    expect(reported).toEqual([]);
  });

  test('the decoding workers start with the engine, told where the 3D Tiles module is', async () => {
    const map = await create({ workers: 2, tiles3dWasmUrl: 'modules/tiles3d.wasm' });
    const [loader] = engineOf(map).last('setTileLoader') ?? [];

    expect(String(Reflect.get(Object(loader), 'tiles3d'))).toContain('modules/tiles3d.wasm');
    // None without workers
    expect(engineOf(await create()).args('setTileLoader')).toEqual([]);
  });
});

describe('device loss', () => {
  test('the new engine gets the layers in their order: one moved over all, the next added under the labels', async () => {
    const map = await create();
    const lines = map.addLines({ data: point });
    const labels = map.addSymbols({ data: [], text: 'name' });
    const circles = map.addCircles({ data: point });

    lines.moveBefore(undefined);
    await loseDevice(map);
    await restoreDevice();

    const fills = map.addFills({ data: point });

    expect(engineOf(map).order).toEqual([circles.id, fills.id, labels.id, lines.id]);
  });

  test('buildings linked to a network above them get its new id', async () => {
    const map = await create();
    const buildings = map.addExtrusions();
    const network = map.addNetwork({ nodes: Float64Array.of(0, 0, 1, 1), edges: Uint32Array.of(0, 1) });

    buildings.linkNetwork(network, 600);
    await loseDevice(map);
    await restoreDevice();

    const fresh = engineOf(map);

    expect(fresh.last('linkExtrusionNetwork')).toEqual([buildings.id, network.id, 600]);
    // Never linked to an id of the old engine
    expect(fresh.args('linkExtrusionNetwork').every(([, id]) => id === network.id)).toBe(true);
  });

  test('buildings and models draped with a raster above them get its new id', async () => {
    const map = await create();
    const buildings = map.addExtrusions();
    const models = map.addModels({ url: 'm.glb', instances: [] });
    const ortho = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });

    buildings.setDrape({ raster: ortho });
    models.setDrape({ raster: ortho, faces: 'all' });
    await loseDevice(map);
    await restoreDevice();

    const fresh = engineOf(map);
    const sent = fresh.args('setDrape');

    expect(sent).toContainEqual([buildings.id, ortho.id, false, 1]);
    expect(sent).toContainEqual([models.id, ortho.id, true, 1]);
  });

  test('a layer that fails to be created again is reported; the others are created', async () => {
    const map = await create();
    const first = map.addLines({ data: point });
    const failing = map.addCircles({ data: point });
    const last = map.addFills({ data: point });

    await loseDevice(map);
    // The next engine fails to create circles
    FakeEngine.failNext.add('addCircles');
    await restoreDevice();
    expect(String(reported[0])).toContain('addCircles failed');
    expect(failing.id).toBe(-1);
    expect(first.id).toBeGreaterThanOrEqual(0);
    expect(last.id).toBeGreaterThanOrEqual(0);
    expect(engineOf(map).args('resize').length).toBe(1);
  });

  test('a device given back after destroy brings nothing back: the new engine freed at once', async () => {
    const map = await create();

    map.addLines({ data: point });
    await loseDevice(map);
    map.destroy();
    await restoreDevice();

    const made = FakeEngine.instances.at(-1);

    expect(made?.freed).toBe(true);
    expect(made?.args('addLines')).toEqual([]);
  });

  test('glyphs arriving after destroy go to the engine that does nothing', async () => {
    const map = await create();
    const engine = engineOf(map);
    const glyphs = map.glyphs;

    map.destroy();

    const calls = engine.calls.length;

    // A range arriving late uploads its page
    (glyphs as unknown as { flush(): void }).flush();
    expect(engine.calls.length).toBe(calls);
  });
});

describe('hover', () => {
  test('a mouse moving over a map nobody listens to draws nothing', async () => {
    const map = await create();

    frames.flush();

    const engine = engineOf(map);
    const renders = engine.args('render').length;

    Array.from({ length: 10 }, (_, i) => i).forEach((i) => {
      canvasOf(map).dispatch('pointermove', { pointerId: 1, pointerType: 'mouse', clientX: i, clientY: i });
      frames.flush();
    });
    expect(engine.args('render').length).toBe(renders);
    expect(engine.args('ground')).toEqual([]);
  });

  test('hoverfeature alone: frames for the picking, no position computed', async () => {
    const map = await create();

    map.on('hoverfeature', () => {});
    frames.flush();

    const engine = engineOf(map);
    const renders = engine.args('render').length;

    map.hover([3, 4]);
    frames.run();
    expect(engine.args('render').length).toBe(renders + 1);
    expect(engine.args('ground')).toEqual([]);
    expect(engine.last('requestPick')?.slice(0, 2)).toEqual([3, 4]);
  });

  test("the canvas's place is read once, not on every pointer move", async () => {
    const map = await create();

    map.on('hover', () => {});

    const canvas = canvasOf(map);

    canvas.left = 100;
    canvas.top = 50;

    const events: unknown[] = [];

    map.on('hover', (e) => events.push(e.point));
    Array.from({ length: 5 }, (_, i) => i).forEach((i) => {
      canvas.dispatch('pointermove', { pointerId: 1, pointerType: 'mouse', clientX: 110 + i, clientY: 60 });
      frames.flush();
    });
    expect(canvas.rectReads).toBe(1);
    expect(events.at(-1)).toEqual([14, 10]);
    // Read again once the map is resized
    (map as unknown as { resize(): void }).resize();
    canvas.left = 0;
    canvas.dispatch('pointermove', { pointerId: 1, pointerType: 'mouse', clientX: 110, clientY: 60 });
    frames.flush();
    expect(canvas.rectReads).toBe(2);
    expect(events.at(-1)).toEqual([110, 10]);
  });

  test('a picking the engine refuses stops the poll under way; an answer that never comes is given up', async () => {
    const map = await create();

    map.on('hoverfeature', () => {});

    const engine = engineOf(map);

    map.hover([1, 1]);
    frames.run();
    // The poll runs; the next request is refused
    engine.canPick = false;
    map.hover([2, 2]);
    frames.flush(100);
    expect(frames.pending).toBe(0);

    const polls = engine.args('pollPick').length;

    // Never answered: at most 30 polls
    engine.canPick = true;
    map.hover([3, 3]);
    frames.flush(100);
    expect(engine.args('pollPick').length - polls).toBe(30);
    expect(frames.pending).toBe(0);
  });
});

describe('models', () => {
  test('a model is created at once; its instances sent as they change', async () => {
    const map = await create();
    const below = map.addLines({ data: point });
    const models = map.addModels({
      url: 'turbine.glb',
      instances: [{ lonLat: [3, 44] }, { lonLat: [3.1, 44.1], altitude: 20, scale: 2 }],
      altitudeReference: 'sea',
    });
    const engine = engineOf(map);

    expect(created(engine)).toEqual(['addLines', 'addModels']);
    expect([below.id, models.id].every((id) => id >= 0)).toBe(true);

    expect(engine.last('addModels')).toEqual(['turbine.glb', 'sea']);
    expect(engine.last('setModelInstances')).toEqual([
      models.id,
      Float64Array.of(3, 44, 0, 0, 0, 0, 1, 3.1, 44.1, 20, 0, 0, 0, 2),
    ]);
    // Changed: sent at once
    models.setInstances([{ lonLat: [1, 2], pitch: 5, roll: 6 }]);
    expect(engine.last('setModelInstances')).toEqual([models.id, Float64Array.of(1, 2, 0, 0, 5, 6, 1)]);
    expect(reported).toEqual([]);
  });

  test("a model's bytes go by a blob URL, revoked once removed; a model needs a url or data", async () => {
    const revoked: string[] = [];
    const revoke = URL.revokeObjectURL;

    URL.revokeObjectURL = (url: string) => revoked.push(url);
    try {
      const map = await create();
      const models = map.addModels({ data: new Uint8Array([1, 2, 3]), instances: [] });
      const [url] = engineOf(map).last('addModels') ?? [];

      expect(String(url)).toStartWith('blob:');
      // Kept for a device loss
      await loseDevice(map);
      await restoreDevice();
      expect(engineOf(map).last('addModels')?.[0]).toBe(url);
      expect(revoked).toEqual([]);
      models.remove();
      expect(revoked).toEqual([String(url)]);
      // Refused before anything is made or kept
      const made = created(engineOf(map)).length;

      expect(() => map.addModels({ instances: [] })).toThrow('a model needs a url or data');
      expect(created(engineOf(map)).length).toBe(made);
    } finally {
      URL.revokeObjectURL = revoke;
    }
  });

  test("a clip on the frames' time plays on in a new engine, from when it started", async () => {
    const map = await create();

    map.addModels({ url: 'a.glb', instances: [{ lonLat: [0, 0] }], animation: { clip: 'Walk' } });
    const [, , , , since] = engineOf(map).last('setModelAnimation') ?? [];

    await loseDevice(map);
    await restoreDevice();
    expect(engineOf(map).last('setModelAnimation')?.[4]).toBe(since);
  });

  test('a model and a device loss: created again in the new engine', async () => {
    const map = await create();

    map.addModels({ url: 'a.glb', instances: [{ lonLat: [0, 0] }] });
    await loseDevice(map);
    await restoreDevice();
    expect(created(engineOf(map))).toEqual(['addModels']);
  });
});

describe('point clouds', () => {
  test("a point cloud is created at once with its style; the engine asks the page for its code's CRS", async () => {
    const map = await create();
    const below = map.addLines({ data: point });
    const cloud = map.addPointCloud({ url: 'https://example.org/lidar.copc.laz', pointSize: 3 });

    expect(cloud.format).toBe('copc');
    cloud.setStyle({ colorBy: 'elevation', edl: true, classifications: { 2: { visible: false } } });

    const full = engineOf(map);

    expect(created(full)).toEqual(['addLines', 'addPointCloud']);
    expect(cloud.id).toBeGreaterThanOrEqual(0);
    expect(below.id).toBeGreaterThanOrEqual(0);

    const [urls, resolve, crs] = full.last('addPointCloud') ?? [];

    // Its file, the one of a cloud of many
    expect(urls).toEqual(['https://example.org/lidar.copc.laz']);

    // The engine reads the WKT itself and asks the page for the CRS its code names: Lambert-93, built in
    const lambert = (resolve as (wkt?: string, code?: number) => { code?: number } | undefined)(undefined, 2154);

    expect(lambert?.code).toBe(2154);
    expect((resolve as (wkt?: string, code?: number) => unknown)(undefined, undefined)).toBeUndefined();

    // Nothing said of its altitudes: the file's
    expect([...(crs as Float64Array)].every(Number.isNaN)).toBe(true);

    const [id, numbers, palette, ramp] = full.last('setPointCloudStyle') ?? [];

    expect(id).toBe(cloud.id);

    // Elevation, 3 px, adaptive, round, EDL of strength 1, no rate limit
    const n = [...(numbers as Float64Array)];

    expect([n[0], n[1], n[3], n[4], n[5], n[13]]).toEqual([2, 3, 1, 1, 1, 0]);
    expect((palette as Uint8Array)[2 * 4 + 3]).toBe(0);
    expect((ramp as Uint8Array).length).toBe(1024);
    expect(reported).toEqual([]);
  });

  test('the Géoplateforme is asked 8 times a second at most; a tileset.json goes to addTiles3d', async () => {
    const map = await create();
    const lidar = map.addPointCloud({ url: 'https://data.geopf.fr/telechargement/download/x.copc.laz' });

    expect(engineOf(map).last('setPointCloudStyle')?.[1]).toSatisfy((n) => (n as Float64Array)[13] === 8);
    expect(() => map.addPointCloud({ url: 'points/tileset.json', pointSize: 4 })).toThrow(/addTiles3d/);
    // @ts-expect-error: the format a script may still pass
    expect(() => map.addPointCloud({ url: 'a.copc.laz', format: '3dtiles' })).toThrow(/addTiles3d/);
    expect(engineOf(map).last('addTiles3d')).toBeUndefined();
    expect(lidar.id).toBeGreaterThanOrEqual(0);
  });

  test('a picked point becomes a feature: its position and attributes; a device loss creates the layer again', async () => {
    const map = await create();
    const cloud = map.addPointCloud({ url: 'a.copc.laz' });
    const engine = engineOf(map) as unknown as Record<string, unknown>;

    engine.pointCloudPoint = (_id: number, index: number, node?: number) =>
      index === 3 && node === 7
        ? { lonLat: [2.35, 48.85], height: 80, altitude: 36, classification: 6, intensity: 9 }
        : undefined;
    expect(cloud.featureAt(3, 7)).toMatchObject({
      geometry: { type: 'Point', coordinates: [2.35, 48.85, 80] },
      properties: { classification: 6 },
    });
    expect(cloud.featureAt(3, 8)).toBeUndefined();
    await loseDevice(map);
    await restoreDevice();
    expect(created(engineOf(map))).toEqual(['addPointCloud']);
    expect(engineOf(map).last('setPointCloudStyle')?.[0]).toBe(cloud.id);
  });

  test('a cloud cut in tiles: the engine follows the camera with its files, from their source', async () => {
    const map = await create();
    const engine = engineOf(map);
    const vpc = map.addPointCloud({ url: 'https://example.org/survey.vpc' });

    // A VPC: read by the engine, from zoom 0
    expect(engine.last('followPointCloudFiles')).toEqual([vpc.id, 'https://example.org/survey.vpc', undefined, 0, 36]);

    const hd = map.addPointCloud({ files: { lidarHd: true }, maxFiles: 9 });

    // LiDAR HD: neither a VPC nor the page's own, from zoom 14
    expect(engine.last('followPointCloudFiles')).toEqual([hd.id, undefined, undefined, 14, 9]);

    const own = async () => [];
    const page = map.addPointCloud({ files: own, minZoom: 12 });

    expect(engine.last('followPointCloudFiles')).toEqual([page.id, undefined, own, 12, 36]);

    // A single file follows nothing
    const calls = engine.calls.filter(([name]) => name === 'followPointCloudFiles').length;

    map.addPointCloud({ url: 'https://example.org/lidar.copc.laz' });
    expect(engine.calls.filter(([name]) => name === 'followPointCloudFiles')).toHaveLength(calls);
  });
});

describe('custom layers', () => {
  /** A custom layer recording its calls */
  const custom = (renderingMode?: '2d' | '3d') => {
    const calls: string[] = [];
    const frames: { matrix: Float32Array; camera: unknown }[] = [];
    const layer = {
      ...(renderingMode ? { renderingMode } : {}),
      onAdd: mock((_device: GPUDevice, _map: unknown) => calls.push('add')),
      render: mock((_device: GPUDevice, frame: { matrixAt(p: [number, number]): Float32Array; camera: unknown }) => {
        calls.push('render');
        frames.push({ matrix: frame.matrixAt([2, 48]), camera: frame.camera });
      }),
      onRemove: mock((_device: GPUDevice, _map: unknown) => calls.push('remove')),
    };

    return { layer, calls, frames };
  };
  /** Draws a frame of the engine, calling the custom layers it holds as the engine does, with their targets */
  const draw = (engine: FakeEngine) => {
    const target = {
      device: engine.device,
      color: {},
      format: 'rgba8unorm',
      depthFormat: 'depth32float',
      width: 2,
      height: 1,
      // The camera of the frame, as the engine gives it with the targets
      camera: engine.cam,
    };

    engine.args('addCustomLayer').forEach(([callback]) => {
      (callback as (t: typeof target) => void)(target);
    });
  };

  test('added, drawn with the matrices of the frame, removed', async () => {
    const map = await create();
    const { layer, calls, frames } = custom('3d');
    const handle = map.addCustomLayer(layer);
    const engine = engineOf(map);

    expect(layer.onAdd).toHaveBeenCalledTimes(1);
    expect(layer.onAdd.mock.calls[0]?.[0]).toBe(engine.device as unknown as GPUDevice);
    expect(layer.onAdd.mock.calls[0]?.[1]).toBe(map);
    expect(engine.last('addCustomLayer')?.[1]).toBe(true);
    expect(handle.id).toBeGreaterThanOrEqual(0);
    expect(handle.implementation).toBe(layer);
    FakeEngine.matrix = Float32Array.of(1, 2, 3);
    try {
      draw(engine);
    } finally {
      FakeEngine.matrix = undefined;
    }
    expect(frames[0]?.matrix).toEqual(Float32Array.of(1, 2, 3));
    handle.remove();
    expect(engine.last('removeLayer')).toEqual([expect.any(Number)]);
    expect(calls).toEqual(['add', 'render', 'remove']);
    // Removed twice, or with the map destroyed: onRemove once
    handle.remove();
    map.destroy();
    expect(layer.onRemove).toHaveBeenCalledTimes(1);
  });

  test("'2d' by default; an error of the page is reported, the frame goes on; matrices only while drawing", async () => {
    const map = await create();
    const { layer } = custom();

    map.addCustomLayer(layer);

    const failing = map.addCustomLayer({
      render: () => {
        throw new Error('page bug');
      },
    });
    const engine = engineOf(map);

    expect(engine.args('addCustomLayer').map(([, depth]) => depth)).toEqual([false, false]);
    // Outside the engine's frame: no matrix
    expect(() => draw(engine)).not.toThrow();
    expect(String(reported[0])).toContain('only available while the layer draws');
    expect(String(reported[1])).toContain('page bug');
    expect(failing.id).toBeGreaterThanOrEqual(0);
  });

  test('the camera of the frame given with the targets, without asking the busy engine', async () => {
    const map = await create();

    map.setCamera({ center: [5, 45], zoom: 12 });

    const { layer, frames: seen } = custom();

    map.addCustomLayer(layer);

    const engine = engineOf(map);
    let asked = 0;

    engine.onRender = () => {
      const before = engine.args('camera').length;

      FakeEngine.matrix = new Float32Array(16);
      draw(engine);
      FakeEngine.matrix = undefined;
      asked += engine.args('camera').length - before;
    };
    map.requestRender();
    frames.flush();
    engine.onRender = undefined;
    expect(seen.at(-1)?.camera).toMatchObject({ center: [5, 45], zoom: 12 });
    expect(asked).toBe(0);
    // Outside the frame, the engine's
    expect(map.getCamera()).toMatchObject({ center: [5, 45], zoom: 12 });
  });

  test('a device lost and given back: onAdd again in the new engine, in its place', async () => {
    const map = await create();
    const below = map.addLines({ data: point });
    const { layer, calls } = custom('3d');

    map.addCustomLayer(layer, { before: below });
    await loseDevice(map);
    await restoreDevice();
    // In its place, under the lines
    expect(created(engineOf(map))).toEqual(['addCustomLayer', 'addLines']);
    // Its objects were lost with the old engine's device: made again on the new one, not freed
    expect(calls).toEqual(['add', 'add']);
  });

  test('the WebGPU device lost: the map made again at once, onAdd again on the new device', async () => {
    const map = await create();
    const below = map.addLines({ data: point });
    const { layer, calls } = custom('3d');

    map.addCustomLayer(layer, { before: below });

    const lost = engineOf(map);
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    lost.loseDevice();
    await new Promise((resolve) => setTimeout(resolve, 0));
    warn.mockRestore();

    const fresh = engineOf(map);

    expect(fresh).not.toBe(lost);
    expect(lost.freed).toBe(true);
    expect(created(fresh)).toEqual(['addCustomLayer', 'addLines']);
    expect(calls).toEqual(['add', 'add']);
    expect(layer.onAdd.mock.calls[1]?.[0]).toBe(fresh.device as unknown as GPUDevice);
  });

  test('each device lost makes the next engine lighter: the low quality, the memory halved each time', async () => {
    const map = await create({ memory: 512 });
    const events: unknown[] = [];
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const lose = async () => {
      engineOf(map).loseDevice();
      await new Promise((resolve) => setTimeout(resolve, 0));
    };

    map.on('gpulost', (event) => events.push(event));
    map.addLines({ data: point });
    expect(map.getQuality()).toBe('high');

    await lose();
    expect(map.getQuality()).toBe('low');
    expect(engineOf(map).last('setMemoryBudget')).toEqual([256 * 2 ** 20]);
    expect(created(engineOf(map))).toEqual(['addLines']);

    await lose();
    expect(engineOf(map).last('setMemoryBudget')).toEqual([128 * 2 ** 20]);
    expect(events).toEqual([
      { reason: 'unknown', message: '', losses: 1, restored: true },
      { reason: 'unknown', message: '', losses: 2, restored: true },
    ]);
    warn.mockRestore();
  });

  test('gpulost and its warning once the new engine is adopted, not before', async () => {
    const map = await create();
    const events: MapEvents['gpulost'][] = [];

    map.on('gpulost', (event) => events.push(event));
    await loseDevice(map);
    // The new device not given yet: nothing said
    expect(events).toEqual([]);
    expect(await restoreDevice()).toEqual(['isard: the GPU device was lost (unknown: ), the map made again, lighter']);
    expect(events).toEqual([{ reason: 'unknown', message: '', losses: 1, restored: true }]);
  });

  test('no new WebGPU device after a loss: reported once with its cause, gpulost not restored, the map blank', async () => {
    const map = await create();
    const events: MapEvents['gpulost'][] = [];
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const lost = engineOf(map);

    map.on('gpulost', (event) => events.push(event));
    map.addLines({ data: point });
    GpuFakeEngine.refusals = 1;
    lost.loseDevice();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(warn).not.toHaveBeenCalled();
    warn.mockRestore();

    expect(reported.map(String)).toEqual([
      'Error: isard: no new WebGPU device after the GPU was lost, the map left blank',
    ]);
    expect(String((reported[0] as Error).cause)).toBe('Error: no adapter');
    expect(events).toEqual([{ reason: 'unknown', message: '', losses: 1, restored: false }]);
    expect(lost.freed).toBe(true);
    expect(engineOf(map)).not.toBe(lost);
  });

  test("an engine the map freed itself: its device's loss leaves the map be", async () => {
    const map = await create();

    map.addLines({ data: point });

    const first = engineOf(map);

    // Replaced (its device lost, a new engine made): the first engine freed, its device destroyed
    await loseDevice(map);
    await restoreDevice();

    const second = engineOf(map);

    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(first.freed).toBe(true);
    expect(engineOf(map)).toBe(second);
    expect(second.freed).toBe(false);
  });

  test("renderCanvas alone: onAdd without a device, the matrices in WebGL's clip depth", async () => {
    const map = await create();
    const engine = engineOf(map);
    const canvas = { width: 8, height: 2 };
    const sizes: number[][] = [];
    const matrices: Float32Array[] = [];
    const layer = {
      renderingMode: '3d' as const,
      onAdd: mock((_device: GPUDevice | undefined, _map: unknown) => undefined),
      renderCanvas: mock((frame: { width: number; height: number; matrixAt(p: [number, number]): Float32Array }) => {
        sizes.push([frame.width, frame.height]);
        matrices.push(frame.matrixAt([2, 48]));

        return canvas as unknown as HTMLCanvasElement;
      }),
      onRemove: mock((_device: GPUDevice | undefined, _map: unknown) => undefined),
    };

    const handle = map.addCustomLayer(layer);

    expect(engine.args('addCustomLayer').length).toBe(0);
    expect(engine.last('addCanvasLayer')?.[1]).toBe(true);
    expect(layer.onAdd.mock.calls[0]).toEqual([undefined, map]);

    // z' = 2z - w in each column: a depth of 0.5 at w = 1 is WebGL's 0
    FakeEngine.matrix = Float32Array.of(1, 0, 0.5, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0.25, 1);
    try {
      const [callback] = engine.last('addCanvasLayer') ?? [];

      expect((callback as (t: { width: number; height: number }) => unknown)({ width: 4, height: 2 })).toBe(canvas);
    } finally {
      FakeEngine.matrix = undefined;
    }
    expect(sizes).toEqual([[4, 2]]);
    expect(Array.from(matrices[0] ?? [])).toEqual([1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 2, 0, 0, 0, -0.5, 1]);
    handle.remove();
    map.destroy();
    expect(layer.onRemove.mock.calls).toEqual([[undefined, map]]);
  });

  test('on WebGPU: render when given, else renderCanvas', async () => {
    const map = await create();
    const engine = engineOf(map);
    const renderCanvas = () => undefined;

    map.addCustomLayer({ render: () => undefined, renderCanvas });
    map.addCustomLayer({ renderCanvas });
    expect(engine.args('addCustomLayer').length).toBe(1);
    expect(engine.args('addCanvasLayer').length).toBe(1);
  });

  test('a 3D Tiles layer added after it leaves it alone: the same engine, its objects kept', async () => {
    const map = await create();
    const { layer, calls } = custom('3d');

    map.addCustomLayer(layer);
    map.addTiles3d({ url: 'city/tileset.json' });
    await settle();
    expect(engineOf(map).args('addCustomLayer').length).toBe(1);
    expect(calls).toEqual(['add']);
  });
});

describe('a flat view in Lambert-93 (#316), in a UTM zone (#252)', () => {
  const plane = (engine: FakeEngine) =>
    engine.calls.filter(([name]) => name === 'setPlane').map(([, args]) => (args as unknown[])[0]);

  test('the projection sent to the engine; the coordinates under a point in it', async () => {
    const map = await create({ projection: 'EPSG:2154' });
    const conic = plane;

    expect(conic(engineOf(map))).toEqual([2154]);
    // The fake engine's ground: a tenth of the pixels in degrees; the Panthéon
    const [x = 0, y = 0] = map.projected([23.460_222, 488.462_222]) ?? [];

    expect(x).toBeCloseTo(652_006, -1);
    expect(y).toBeCloseTo(6_860_885, -2);
    expect(map.projected([23.5, 488.5], 'EPSG:4326')?.map((v) => Math.round(v * 100) / 100)).toEqual([2.35, 48.85]);
    map.setProjection('mercator');
    expect(conic(engineOf(map)).at(-1)).toBeUndefined();
  });

  test("an overseas territory's UTM zone: sent, its coordinates under a point", async () => {
    const map = await create({ projection: 'EPSG:5490' });

    expect(plane(engineOf(map))).toEqual([5490]);

    // The fake engine's ground: a tenth of the pixels in degrees; Pointe-à-Pitre (UTM 20 N)
    const [x = 0, y = 0] = map.projected([-615.333, 162.411]) ?? [];

    expect(x).toBeCloseTo(656_749, -1);
    expect(y).toBeCloseTo(1_796_166, -1);
    map.setProjection('EPSG:2975');
    expect(plane(engineOf(map)).at(-1)).toBe(2975);
  });
});
