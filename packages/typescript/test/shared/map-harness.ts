/**
 * The map without a GPU, for the tests of a file: a recording engine, a minimal DOM, a browser giving a WebGPU adapter
 * (`gpu.adapter`) and frames run by hand. A test file calls `mapHarness()` at its top: the DOM's globals set for the
 * file and restored after it, no engine loaded at its start and none left at its end, the maps it makes destroyed
 * after each test.
 */
import { afterAll, afterEach, beforeAll, beforeEach, mock, spyOn } from 'bun:test';
import type { GeoMapOptions } from '../../src/types.ts';
import { domGlobals, EMPTY_WASM, FakeElement, type FakeEngine, Frames, GpuFakeEngine, setGlobals } from './fakes.ts';

/** A stand-in for Worker: the tile loader only creates its workers with the first tile */
class NoWorker {
  postMessage() {}
  terminate() {}
}

export const mapHarness = async () => {
  const frames = new Frames();
  const reported: unknown[] = [];
  /** The status the engine's downloads are answered with */
  const downloads = { status: 200 };
  const fetchMock = mock(
    async (_url: unknown, _init?: RequestInit) => new Response(EMPTY_WASM, { status: downloads.status }),
  );
  /** The browser's WebGPU: the adapter it gives (none: a browser without WebGPU) */
  const gpu = { adapter: {} as object | null, requestAdapter: async () => gpu.adapter };
  let ownGpu: PropertyDescriptor | undefined;
  const restore = setGlobals({
    ...domGlobals(frames),
    fetch: fetchMock,
    reportError: (error: unknown) => reported.push(error),
    Worker: NoWorker,
  });
  const { GeoMap } = await import('../../src/map.ts');
  const { forgetEngines } = await import('../../src/engine-loader.ts');

  type Map = Awaited<ReturnType<typeof GeoMap.create>>;

  /** Lets the next engine be made (`restoreDevice`) */
  let release: () => void = () => undefined;
  /** Maps made by a test, destroyed after it: they share the frame scheduler */
  const maps: Map[] = [];

  beforeAll(() => {
    forgetEngines();
    ownGpu = Object.getOwnPropertyDescriptor(navigator, 'gpu');
    Object.defineProperty(navigator, 'gpu', { configurable: true, value: gpu });
  });
  afterAll(() => {
    forgetEngines();
    restore();
    if (ownGpu) Object.defineProperty(navigator, 'gpu', ownGpu);
    else Reflect.deleteProperty(navigator, 'gpu');
  });
  beforeEach(() => {
    frames.flush();
    reported.length = 0;
  });
  afterEach(() => {
    maps.splice(0).forEach((map) => {
      map.destroy();
    });
    // A device lost and not given back: the next test's engines made at once
    GpuFakeEngine.gate = undefined;
    release();
  });

  /** A map with no basemap, no controls and no workers unless asked */
  const create = async (
    options: GeoMapOptions = {},
  ): Promise<{ map: Map; engine: FakeEngine; container: FakeElement }> => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      basemap: 'none',
      hillshade: 0,
      attributionControl: false,
      workers: false,
      ...options,
    });

    maps.push(map);

    return { map, engine: map.engine as unknown as FakeEngine, container };
  };

  const canvasOf = (map: Map) => map.canvas as unknown as FakeElement;

  const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

  /** The map's WebGPU device lost: the engine dropped, the next one held back until `restoreDevice` */
  const loseDevice = async (map: Map): Promise<void> => {
    GpuFakeEngine.gate = new Promise((resolve) => {
      release = resolve;
    });
    (map.engine as unknown as FakeEngine).loseDevice();
    await settle();
  };

  /** The next engine made (a new device), adopted by the map; the warnings it gives, kept out of the test's output */
  const restoreDevice = async (): Promise<string[]> => {
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);

    GpuFakeEngine.gate = undefined;
    release();
    await settle();

    const warnings = warn.mock.calls.map((args) => String(args[0]));

    warn.mockRestore();

    return warnings;
  };

  return {
    frames,
    reported,
    downloads,
    fetchMock,
    gpu,
    GeoMap,
    forgetEngines,
    maps,
    create,
    canvasOf,
    loseDevice,
    restoreDevice,
  };
};
