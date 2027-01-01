/** An immersive session with a fake WebXR: the controllers' rays handed to the engine, a trigger, a hand gripping, the
 * map laid on a surface in AR */
import { afterAll, describe, expect, test } from 'bun:test';
import type { Engine } from '../../src/generated/wasm/isard_webgpu.js';
import { startXR, withXrAdapters, type XRSelectEvent, xrSupported } from '../../src/map/xr.ts';
import { webglDepth } from '../../src/util/clip-depth.ts';

type Listener = (event: unknown) => void;

/** A pose at `position`, looking along `forward` (the pose's -z), as WebXR gives it */
const pose = (position: [number, number, number], forward: [number, number, number] = [0, 0, -1]) => {
  const matrix = new Float32Array(16);

  matrix.set(
    forward.map((f) => -f),
    8,
  );
  matrix.set([...position, 1], 12);

  return { transform: { position: { x: position[0], y: position[1], z: position[2] }, matrix } };
};

/** A controller in the right hand: its ray and grip spaces, where the test puts them */
const controller = { handedness: 'right', targetRayMode: 'tracked-pointer', targetRaySpace: 'ray', gripSpace: 'grip' };
const poses = new Map<unknown, ReturnType<typeof pose>>();
const listeners = new Map<string, Listener[]>();
const frames: ((time: number, frame: unknown) => void)[] = [];
/** The surface the device looks at (none: null), and whether its hit-test source was let go */
const surface: { at: ReturnType<typeof pose> | null; cancelled: boolean } = { at: null, cancelled: false };
const xrFrame = {
  getHitTestResults: () => (surface.at ? [{ getPose: () => surface.at }] : []),
  getViewerPose: () => ({
    ...pose([0, 1.6, 0]),
    views: [{ projectionMatrix: new Float32Array(16), transform: { inverse: { matrix: new Float32Array(16) } } }],
  }),
  getPose: (space: unknown) => poses.get(space) ?? null,
};
const session = {
  inputSources: [controller],
  requestReferenceSpace: async () => 'floor',
  requestAnimationFrame: (callback: (time: number, frame: unknown) => void) => frames.push(callback),
  updateRenderState: () => undefined,
  requestHitTestSource: async () => ({
    cancel: () => {
      surface.cancelled = true;
    },
  }),
  addEventListener: (type: string, listener: Listener) =>
    listeners.set(type, [...(listeners.get(type) ?? []), listener]),
  end: async () => {
    listeners.get('end')?.forEach((l) => {
      l({});
    });
  },
};
const fire = (type: string) => {
  listeners.get(type)?.forEach((l) => {
    l({ inputSource: controller, frame: xrFrame });
  });
};
/** Draws the next frame of the session */
const tick = () => frames.shift()?.(0, xrFrame);

const previous = Reflect.get(navigator, 'xr');

Object.defineProperty(navigator, 'xr', {
  configurable: true,
  value: { isSessionSupported: async () => true, requestSession: async () => session },
});
/** WebXR's binding of WebGPU: a projection layer of one texture, the eye its only layer */
Reflect.set(
  globalThis,
  'XRGPUBinding',
  class {
    getPreferredColorFormat = () => 'rgba8unorm';
    createProjectionLayer = () => ({});
    getViewSubImage = () => ({
      colorTexture: { width: 100, height: 50, depthOrArrayLayers: 1 },
      viewport: { x: 0, y: 0, width: 50, height: 50 },
      getViewDescriptor: () => ({}),
    });
  },
);
afterAll(() => {
  Object.defineProperty(navigator, 'xr', { configurable: true, value: previous });
  Reflect.deleteProperty(globalThis, 'XRGPUBinding');
});

/** An engine drawing a session's frames through WebGPU: `draw` gets each frame's placement and rays */
const gpuEngine = (draw: (placement: Float64Array, rays: Float64Array) => void) => ({
  gpuDevice: () => ({}),
  requestPickXr: () => 0,
  endXr: () => undefined,
  renderXrTexture: (...args: unknown[]) => {
    const [placement, rays] = args.slice(7) as [Float64Array, Float64Array];

    draw(placement, rays);

    return false;
  },
});

describe('immersive session', () => {
  test("the controllers' rays to the engine; a trigger on the ground selects there and takes you; a hand drags", async () => {
    const drawn: { placement: number[]; rays: number[] }[] = [];
    const selected: XRSelectEvent[] = [];
    const engine = gpuEngine((placement, rays) => drawn.push({ placement: [...placement], rays: [...rays] }));
    const xr = await startXR(
      {
        engine: () => engine as unknown as Engine,
        center: () => [2.35, 48.85],
        elevationAt: () => 35,
        pause: () => undefined,
        featureAt: (hit) => ({ layer: undefined as never, index: hit.index, feature: undefined }),
      },
      'immersive-vr',
      { onSelect: (event) => selected.push(event) },
    );

    // Held at the hip, pointing 45° down ahead: it meets the floor 1 m ahead
    poses.set('ray', pose([0, 1, 0], [0, -Math.SQRT1_2, -Math.SQRT1_2]));
    poses.set('grip', pose([0, 1, 0]));
    tick();

    const [first] = drawn;

    expect(first?.placement).toEqual([2.35, 48.85, 35, 1, 0, 0]);
    expect(first?.rays.slice(0, 3)).toEqual([0, 1, 0]);
    expect(first?.rays[3]).toBeCloseTo(0, 9);
    expect(first?.rays[4]).toBe(0);
    expect(first?.rays[5]).toBeCloseTo(-1, 9);
    expect(first?.rays[6]).toBe(1);

    // The trigger: the point a metre north selected, and you are taken there
    fire('select');
    expect(selected).toHaveLength(1);
    expect(selected[0]?.hand).toBe('right');
    expect(selected[0]?.lonLat?.[1]).toBeGreaterThan(48.85);

    const there = xr.getPlacement();

    expect(there.center[1]).toBeCloseTo(selected[0]?.lonLat?.[1] ?? 0, 12);

    // Pointing up: nothing to select, the ray drawn a few metres long, ending on nothing
    poses.set('ray', pose([0, 1, 0], [0, 1, 0]));
    tick();
    expect(drawn.at(-1)?.rays.slice(3)).toEqual([0, 4, 0, 0]);
    fire('select');
    expect(selected).toHaveLength(1);

    // The grip: the map follows the hand, a metre east and 20 cm up
    fire('squeezestart');
    poses.set('grip', pose([1, 1.2, 0]));
    tick();

    const dragged = xr.getPlacement();

    expect(dragged.center[0]).toBeLessThan(there.center[0]);
    expect(dragged.lift).toBeCloseTo(0.2, 6);
    fire('squeezeend');
    poses.set('grip', pose([3, 1, 0]));
    tick();
    expect(xr.getPlacement()).toEqual(dragged);

    // Set again: the controllers' moves forgotten
    xr.setPlacement({ center: [2, 48], altitude: 10 });
    expect(xr.getPlacement()).toEqual({ center: [2, 48], altitude: 10, scale: 1, heading: 0, lift: 0 });
    await xr.end();
  });

  test('in AR the map follows the surface looked at, laid there by a tap once it found one', async () => {
    listeners.clear();
    frames.length = 0;

    const drawn: number[][] = [];
    const engine = gpuEngine((placement, rays) => drawn.push([...placement, ...rays.slice(-7)]));
    const xr = await startXR(
      {
        engine: () => engine as unknown as Engine,
        center: () => [2.35, 48.85],
        elevationAt: () => 35,
        pause: () => undefined,
        featureAt: (hit) => ({ layer: undefined as never, index: hit.index, feature: undefined }),
      },
      'immersive-ar',
      { scale: 2000 },
    );

    // No surface yet: the map at its lift, a tap lays nothing
    poses.clear();
    tick();
    expect(xr.getPlacement().lift).toBe(0.8);
    fire('select');
    expect(surface.cancelled).toBe(false);

    // A table 70 cm up, a metre ahead: the map's center there, the surface marked
    surface.at = pose([0.2, 0.7, -1]);
    tick();

    const on = xr.getPlacement();

    expect(on.lift).toBeCloseTo(0.7, 6);
    expect(on.center[0]).toBeLessThan(2.35);
    expect(drawn.at(-1)?.slice(-7)).toEqual([0.2, 0.7, -1, 0.2, 0.7, -1, 1]);

    // Laid: the surface let go, the map stays as the device looks elsewhere
    fire('select');
    expect(surface.cancelled).toBe(true);
    surface.at = pose([3, 0, -2]);
    tick();
    expect(xr.getPlacement()).toEqual(on);
    await xr.end();
  });

  test('a trigger picks the feature its ray points at, a façade too, answered a frame or two later', async () => {
    listeners.clear();
    frames.length = 0;

    const selected: XRSelectEvent[] = [];
    const asked: number[][] = [];
    let polls = 0;
    const engine = {
      ...gpuEngine(() => undefined),
      requestPickXr: (ray: Float64Array, _placement: Float64Array, ground: Float64Array) => {
        asked.push([...ray, ground.length]);

        return 7;
      },
      // The GPU's answer on the second frame
      pollPick: (id: number) => {
        polls += 1;

        return polls >= 2 && id === 7 ? { hit: { layer: 3, index: 42 } } : undefined;
      },
    };
    const xr = await startXR(
      {
        engine: () => engine as unknown as Engine,
        center: () => [2.35, 48.85],
        elevationAt: () => 35,
        pause: () => undefined,
        featureAt: (hit) => ({ layer: undefined as never, index: hit.index, feature: undefined }),
      },
      'immersive-vr',
      { onSelect: (event) => selected.push(event) },
    );

    // Level, at a building's wall ahead: no ground met, nobody taken anywhere
    poses.set('ray', pose([0, 1.5, 0], [0, 0, -1]));
    fire('select');
    expect(asked).toEqual([[0, 1.5, 0, 0, 0, -1, 0]]);
    expect(selected).toHaveLength(0);
    tick();
    expect(selected).toHaveLength(0);
    tick();
    expect(selected).toEqual([
      { hand: 'right', feature: { layer: undefined as never, index: 42, feature: undefined } },
    ]);
    expect(xr.getPlacement().center).toEqual([2.35, 48.85]);
    await xr.end();
  });

  test("through WebGPU: a projection layer of the map's device, each eye into its layer of its texture", async () => {
    const xrSystem = Reflect.get(navigator, 'xr') as { requestSession: unknown };
    const request = xrSystem.requestSession;
    const asked: unknown[] = [];
    const states: unknown[] = [];
    const device = { label: "the map's device" };
    const texture = { width: 64, height: 32, depthOrArrayLayers: 2 };
    const drawn: unknown[][] = [];

    xrSystem.requestSession = async (_mode: string, options: unknown) => {
      asked.push(options);

      return { ...session, updateRenderState: (state: unknown) => states.push(state) };
    };
    Reflect.set(
      globalThis,
      'XRGPUBinding',
      class {
        constructor(_session: unknown, given: unknown) {
          expect(given).toBe(device);
        }
        getPreferredColorFormat = () => 'bgra8unorm';
        createProjectionLayer = (init: unknown) => ({ init });
        getViewSubImage = () => ({
          colorTexture: texture,
          viewport: { x: 0, y: 0, width: 64, height: 32 },
          getViewDescriptor: () => ({ baseArrayLayer: 1 }),
        });
      },
    );
    try {
      let texturesKept = true;
      const engine = {
        gpuDevice: () => device,
        endXr: () => {
          texturesKept = false;
        },
        renderXrTexture: (...args: unknown[]) => {
          drawn.push(args);

          return false;
        },
      };
      const xr = await startXR(
        {
          engine: () => engine as unknown as Engine,
          center: () => [2.35, 48.85],
          elevationAt: () => 35,
          pause: () => undefined,
          featureAt: () => undefined,
        },
        'immersive-vr',
      );

      expect(asked).toEqual([{ requiredFeatures: ['webgpu'], optionalFeatures: ['local-floor'] }]);
      expect(states).toEqual([
        { layers: [{ init: { colorFormat: 'bgra8unorm' } }], depthNear: 0.05, depthFar: 100_000 },
      ]);
      // The frames the sessions before left asked for end at once: up to this session's
      while (frames.length && !drawn.length) tick();

      const [args] = drawn;

      expect(args?.slice(0, 5)).toEqual([texture, 'bgra8unorm', 64, 32, 2]);
      expect([...((args?.[5] as Float64Array | undefined) ?? [])].slice(0, 4)).toEqual([0, 0, 64, 32]);
      expect(args?.[6]).toEqual(Uint32Array.of(1));
      expect(texturesKept).toBe(true);
      await xr.end();
      expect(texturesKept).toBe(false);
    } finally {
      xrSystem.requestSession = request;
      Reflect.deleteProperty(globalThis, 'XRGPUBinding');
    }
  });

  test('a session whose layer or space cannot be made is ended, not left in the headset', async () => {
    const host = {
      engine: () => gpuEngine(() => undefined) as unknown as Engine,
      center: (): [number, number] => [0, 0],
      elevationAt: () => undefined,
      pause: () => undefined,
      featureAt: () => undefined,
    };
    const own = Reflect.get(globalThis, 'XRGPUBinding');
    const previousSpace = session.requestReferenceSpace;
    let ended = 0;

    listeners.set('end', [() => (ended += 1)]);
    Reflect.set(
      globalThis,
      'XRGPUBinding',
      class {
        getPreferredColorFormat = () => 'rgba8unorm';
        createProjectionLayer = () => {
          throw new Error('no layer');
        };
      },
    );
    await expect(startXR(host, 'immersive-vr')).rejects.toThrow('cannot draw the session');
    expect(ended).toBe(1);
    Reflect.set(
      globalThis,
      'XRGPUBinding',
      class {
        getPreferredColorFormat = () => 'rgba8unorm';
        createProjectionLayer = () => ({});
      },
    );
    session.requestReferenceSpace = async () => {
      throw new Error('no space');
    };
    await expect(startXR(host, 'immersive-vr')).rejects.toThrow('no space');
    expect(ended).toBe(2);
    session.requestReferenceSpace = previousSpace;
    Reflect.set(globalThis, 'XRGPUBinding', own);
  });

  test('a session left while it starts is refused, the map never paused', async () => {
    const paused: boolean[] = [];
    const previousSpace = session.requestReferenceSpace;

    const own = Reflect.get(globalThis, 'XRGPUBinding');

    Reflect.set(
      globalThis,
      'XRGPUBinding',
      class {
        getPreferredColorFormat = () => 'rgba8unorm';
        createProjectionLayer = () => ({});
      },
    );
    listeners.delete('end');
    session.requestReferenceSpace = async () => {
      // The user takes the headset off meanwhile
      await session.end();

      return 'floor';
    };
    await expect(
      startXR(
        {
          engine: () => gpuEngine(() => undefined) as unknown as Engine,
          center: () => [0, 0],
          elevationAt: () => undefined,
          pause: (p) => paused.push(p),
          featureAt: () => undefined,
        },
        'immersive-vr',
      ),
    ).rejects.toThrow('ended before it was drawn');
    expect(paused).toEqual([]);
    session.requestReferenceSpace = previousSpace;
    Reflect.set(globalThis, 'XRGPUBinding', own);
  });

  test('a browser that does not bind WebXR to WebGPU: no session, said so', async () => {
    const host = {
      engine: () =>
        ({ gpuDevice: () => ({}), renderXrTexture: () => false, endXr: () => undefined }) as unknown as Engine,
      center: (): [number, number] => [0, 0],
      elevationAt: () => undefined,
      pause: () => undefined,
      featureAt: () => undefined,
    };

    await expect(startXR(host, 'immersive-vr')).rejects.toThrow('does not bind WebXR to WebGPU (XRGPUBinding)');
  });

  test('supported only where the browser also binds WebXR to WebGPU (XRGPUBinding)', async () => {
    Reflect.deleteProperty(globalThis, 'XRGPUBinding');
    expect(await xrSupported('immersive-vr')).toBe(false);
    Reflect.set(globalThis, 'XRGPUBinding', class {});
    try {
      expect(await xrSupported('immersive-vr')).toBe(true);
    } finally {
      Reflect.deleteProperty(globalThis, 'XRGPUBinding');
    }
  });

  test("a WebGPU session's projection (depth 0 to 1) to OpenGL's depth (-1 to 1)", () => {
    const [near, far, f] = [0.05, 1000, 1.5];
    // Right-handed, looking down -z: WebGPU's depth, then OpenGL's
    const webGpu = [f, 0, 0, 0, 0, f, 0, 0, 0, 0, far / (near - far), -1, 0, 0, (near * far) / (near - far), 0];
    const openGl = [
      f,
      0,
      0,
      0,
      0,
      f,
      0,
      0,
      0,
      0,
      (far + near) / (near - far),
      -1,
      0,
      0,
      (2 * far * near) / (near - far),
      0,
    ];

    Array.from(webGpu, webglDepth(webGpu)).forEach((value, k) => {
      expect(value).toBeCloseTo(openGl[k] ?? Number.NaN, 9);
    });
  });

  test('a WebGPU engine made on an adapter fit for immersive sessions, asked again as usual where none is', async () => {
    const asked: unknown[] = [];
    const answers: unknown[] = [null, 'the adapter'];
    const gpu = {
      requestAdapter: async (options?: unknown) => {
        asked.push(options);

        return answers.shift();
      },
    };
    const previousGpu = Reflect.get(navigator, 'gpu');

    Object.defineProperty(navigator, 'gpu', { configurable: true, value: gpu });
    Reflect.set(globalThis, 'XRGPUBinding', class {});
    try {
      const adapter = await withXrAdapters(() => gpu.requestAdapter({ powerPreference: 'high-performance' }));

      expect(adapter).toBe('the adapter');
      expect(asked).toEqual([
        { powerPreference: 'high-performance', xrCompatible: true },
        { powerPreference: 'high-performance' },
      ]);
      // Given back as it was once the engine is made
      expect(Object.hasOwn(gpu, 'requestAdapter')).toBe(true);
      await gpu.requestAdapter({});
      expect(asked.at(-1)).toEqual({});
    } finally {
      Object.defineProperty(navigator, 'gpu', { configurable: true, value: previousGpu });
      Reflect.deleteProperty(globalThis, 'XRGPUBinding');
    }
  });
});

test("two maps made together: the page's `requestAdapter` is its own again once both are", async () => {
  const requestAdapter = async () => 'the adapter';
  const gpu = { requestAdapter };
  const previousGpu = Reflect.get(navigator, 'gpu');
  let end: () => void = () => undefined;

  Object.defineProperty(navigator, 'gpu', { configurable: true, value: gpu });
  Reflect.set(globalThis, 'XRGPUBinding', class {});
  try {
    const slow = withXrAdapters(() => new Promise<void>((resolve) => (end = resolve)));

    await withXrAdapters(async () => undefined);
    // The first map still being made
    expect(gpu.requestAdapter).not.toBe(requestAdapter);
    end();
    await slow;
    expect(gpu.requestAdapter).toBe(requestAdapter);
  } finally {
    Object.defineProperty(navigator, 'gpu', { configurable: true, value: previousGpu });
    Reflect.deleteProperty(globalThis, 'XRGPUBinding');
  }
});
