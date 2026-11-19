/**
 * The map without WebGL, for the tests of a file: a recording engine, a minimal DOM and frames run by hand. A test file
 * calls `mapHarness()` at its top: the DOM's globals set for the file and restored after it, no engine loaded at its
 * start and none left at its end, the maps it makes destroyed after each test.
 */
import { afterAll, afterEach, beforeAll, beforeEach, mock } from 'bun:test';
import type { GeoMapOptions } from '../../src/types.ts';
import { domGlobals, EMPTY_WASM, FakeElement, type FakeEngine, Frames, setGlobals } from './fakes.ts';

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
  const fetchMock = mock(async (_url: unknown) => new Response(EMPTY_WASM, { status: downloads.status }));
  const restore = setGlobals({
    ...domGlobals(frames),
    fetch: fetchMock,
    reportError: (error: unknown) => reported.push(error),
    Worker: NoWorker,
  });
  const { GeoMap } = await import('../../src/map.ts');
  const { forgetEngines } = await import('../../src/engine-loader.ts');

  type Map = Awaited<ReturnType<typeof GeoMap.create>>;

  /** Maps made by a test, destroyed after it: they share the frame scheduler */
  const maps: Map[] = [];

  beforeAll(forgetEngines);
  afterAll(() => {
    forgetEngines();
    restore();
  });
  beforeEach(() => {
    frames.flush();
    reported.length = 0;
  });
  afterEach(() => {
    maps.splice(0).forEach((map) => {
      map.destroy();
    });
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

  /** The context restored: the engine on wgpu is made again asynchronously, awaited */
  const restoreContext = async (map: Map): Promise<void> => {
    canvasOf(map).dispatch('webglcontextrestored');
    await new Promise((resolve) => setTimeout(resolve, 0));
  };

  return { frames, reported, downloads, fetchMock, GeoMap, forgetEngines, maps, create, canvasOf, restoreContext };
};
