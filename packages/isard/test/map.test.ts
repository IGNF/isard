/** The map without WebGL: a recording engine, a minimal DOM and frames run by hand */
import { afterAll, afterEach, beforeEach, describe, expect, mock, test } from 'bun:test';
import type { Feature, Position } from '../src/layers/features.ts';
import type { GeoMapOptions, Point } from '../src/types.ts';
import type { PickResult } from '../src/wasm/isard_webgpu.js';
import {
  domGlobals,
  EMPTY_WASM,
  FakeElement,
  type FakeEngine,
  FakeResizeObserver,
  Frames,
  setGlobals,
  wasm,
} from './fakes.ts';

const frames = new Frames();
const reported: unknown[] = [];
let fetchStatus = 200;
const fetchMock = mock(async (_url: unknown) => new Response(EMPTY_WASM, { status: fetchStatus }));

/** A stand-in for Worker: the tile loader only creates its workers with the first tile */
class NoWorker {
  postMessage() {}
  terminate() {}
}

const restore = setGlobals({
  ...domGlobals(frames),
  fetch: fetchMock,
  reportError: (error: unknown) => reported.push(error),
  Worker: NoWorker,
});
afterAll(restore);

const { GeoMap } = await import('../src/map.ts');
const { defaultEasing } = await import('../src/util/animation.ts');
const { memoryBudget } = await import('../src/map/engine-settings.ts');
const { TileLoader } = await import('../src/decoding/loader.ts');
const { geoplateformeWms, geoplateformeWmts } = await import('../src/geoplateforme.ts');
const {
  BODY_TERRAINS,
  IGN_ATTRIBUTION,
  OPENFREEMAP_ATTRIBUTION,
  TERRAIN_TILES,
  TERRAIN_TILES_ATTRIBUTION,
  TERRAIN_URL,
} = await import('../src/basemap/basemaps.ts');

type Map = Awaited<ReturnType<typeof GeoMap.create>>;

/** Maps made by a test, destroyed after it: they share the frame scheduler */
const maps: Map[] = [];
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

beforeEach(() => {
  frames.flush();
  reported.length = 0;
});

describe('loading the engine', () => {
  // First in the file: a successful load is kept for the page
  test('a failed download is reported with its status, and tried again by the next map', async () => {
    // The decoding worker's tests call init too (the module mock is shared)
    const inits = wasm.init.mock.calls.length;

    fetchStatus = 404;
    // No WebGPU here: its WebGL2 fallback
    await expect(create({ webgl2WasmUrl: 'engine.wasm' })).rejects.toThrow(
      'isard: failed to load the engine from engine.wasm: 404',
    );
    fetchStatus = 200;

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

describe('options', () => {
  test('GPU timing: none without an engine built to profile; its flat timings read as parts, the layers as handles', async () => {
    const { map, engine } = await create();

    expect(map.setGpuTiming(true)).toBe(false);
    expect(map.gpuTimings()).toBeUndefined();

    const lines = map.addLines({ data: [] });
    const fake = engine as unknown as Record<string, unknown>;

    fake.setGpuTiming = (on: boolean) => on;
    // Frame 7: the ground 1.5 ms, the lines' layer 2.5 ms
    fake.gpuTimings = () => Float64Array.of(7, 1, -1, 1.5, 2, lines.id, 2.5);
    expect(map.setGpuTiming(true)).toBe(true);
    expect(map.gpuTimings()).toEqual({
      frame: 7,
      ms: 4,
      parts: [
        { part: 'ground', ms: 1.5 },
        { part: 'layer', ms: 2.5, layer: lines },
      ],
    });
  });

  test("antialias: given to the engine at its creation, the engine's default without it", async () => {
    expect((await create()).engine.antialias).toBeUndefined();
    expect((await create({ antialias: false })).engine.antialias).toBe(false);
  });

  test('memory: its budget given to each engine before its layers, what each layer holds by its handle', async () => {
    const { engine, map } = await create({ memory: 300 });
    const ortho = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });
    const lines = map.addLines({ data: [] });

    expect(engine.last('setMemoryBudget')).toEqual([300 * 2 ** 20]);
    expect(engine.calls.findIndex(([name]) => name === 'setMemoryBudget')).toBeLessThan(
      engine.calls.findIndex(([name]) => name.startsWith('add')),
    );
    // The raster's pool, the relief's (id 0): the lines hold no tiles
    engine.memoryValue = Float64Array.of(ortho.id, 64 << 20, 0, 64 << 20);
    expect(map.memory()).toEqual({
      budget: 300 * 2 ** 20,
      held: 128 << 20,
      layers: [{ layer: ortho, bytes: 64 << 20 }],
    });
    expect(map.memory().layers.some(({ layer }) => layer === lines)).toBe(false);
    // 'auto': 1024 MB elsewhere
    expect((await create()).engine.last('setMemoryBudget')).toEqual([1024 * 2 ** 20]);

    // 256 on a touch screen
    const media = globalThis.matchMedia;

    globalThis.matchMedia = ((query: string) => ({ matches: query === '(pointer: coarse)' })) as typeof matchMedia;
    try {
      expect(memoryBudget('auto')).toBe(256 * 2 ** 20);
      expect(memoryBudget(512)).toBe(512 * 2 ** 20);
    } finally {
      globalThis.matchMedia = media;
    }
  });

  test('defaults reach the engine', async () => {
    const { engine, map } = await create();

    // The Earth, WGS 84, first: the layers' shaders may take its size
    expect(engine.calls[0]).toEqual([
      'setBody',
      [6378137, 1 / 298.257223563, Float32Array.of(0.42, 0.66, 1, 1), -450, 8900],
    ]);
    expect(engine.last('setZoomRange')).toEqual([0, 22]);
    expect(engine.last('setMaxPitch')).toEqual([70]);
    expect(engine.last('setGlobe')).toEqual([true]);
    expect(engine.last('setSky')).toEqual([true]);
    expect(engine.last('setAtmosphere')).toEqual([undefined]);
    expect(engine.last('setTerrain')).toEqual([undefined, 1, undefined, undefined, undefined]);
    expect(engine.last('setImmediateLoading')).toEqual([true]);

    const background = engine.last('setBackground') as number[];

    expect(background.map((v) => Math.round(v * 255))).toEqual([0xf2, 0xf2, 0xf0]);
    // The default camera, the canvas sized at the device pixel ratio
    expect(map.getCamera()).toEqual({ center: [2.4246, 48.8457], zoom: 13, pitch: 0, bearing: 0 });
    expect(engine.last('resize')).toEqual([800, 600, 2]);
    expect([canvasOf(map).width, canvasOf(map).height]).toEqual([1600, 1200]);
  });

  test('quality: fewer pixels, no sun shadows at low, its event; back to high', async () => {
    const { engine, map } = await create({ sun: { azimuth: 200, altitude: 40 } });
    const seen: string[] = [];

    map.on('quality', ({ quality }) => seen.push(quality));
    expect(engine.last('setSun')?.[2]).toBeCloseTo(0.35);
    map.setQuality('medium');
    // At most 1.5 device pixels a CSS pixel
    expect(engine.last('resize')).toEqual([800, 600, 1.5]);
    map.setQuality('low');
    expect(engine.last('resize')).toEqual([800, 600, 1]);
    // The sun's light stays, its shadows go
    expect(engine.last('setSun')?.slice(0, 3)).toEqual([200, 40, 0]);
    expect(map.getQuality()).toBe('low');
    map.setQuality('high');
    expect(engine.last('resize')).toEqual([800, 600, 2]);
    expect(engine.last('setSun')?.[2]).toBeCloseTo(0.35);
    expect(seen).toEqual(['medium', 'low', 'high']);
  });

  test('given options are normalized', async () => {
    const { engine, map } = await create({
      minZoom: 3,
      maxZoom: 12,
      maxPitch: 45,
      projection: 'mercator',
      sky: false,
      loading: 'progressive' as never,
      background: '#ff0000',
      terrain: { exaggeration: 2 },
      center: [5, 45],
      zoom: 8,
    });

    expect(engine.last('setZoomRange')).toEqual([3, 12]);
    expect(engine.last('setMaxPitch')).toEqual([45]);
    expect(engine.last('setGlobe')).toEqual([false]);
    expect(engine.last('setSky')).toEqual([false]);
    expect(engine.last('setImmediateLoading')).toEqual([false]);
    expect(engine.last('setBackground')).toEqual([1, 0, 0]);
    expect(engine.last('setTerrain')?.slice(0, 4)).toEqual([TERRAIN_TILES.url, 2, 14, false]);
    expect(map.getCamera()).toMatchObject({ center: [5, 45], zoom: 8 });
  });

  test('terrain: true takes every default; setTerrain(false) removes it', async () => {
    const { engine, map } = await create({ terrain: true });
    // The worldwide Terrain Tiles, decoded by a loader of the page, the altitudes as served
    const [url, exaggeration, maxZoom, geoid, loader] = engine.last('setTerrain') ?? [];

    expect([url, exaggeration, maxZoom, geoid]).toEqual([TERRAIN_TILES.url, 1, 14, false]);
    expect(loader).toBeInstanceOf(Function);
    // The same loader for the same tiles: the engine keeps them when the exaggeration changes
    map.setTerrain({ exaggeration: 2 });
    expect(engine.last('setTerrain')?.[4]).toBe(loader);
    map.setTerrain(false);
    expect(engine.last('setTerrain')).toEqual([undefined, 1, undefined, undefined, undefined]);
  });

  test("the IGN's terrain model by name, raised by the geoid; another encoding decoded by a loader", async () => {
    const { engine, map } = await create({ terrain: 'ign' });

    expect(engine.last('setTerrain')).toEqual([TERRAIN_URL, 1, 15, true, undefined]);
    map.setTerrain({ model: 'ign', exaggeration: 1.5, geoid: false });
    expect(engine.last('setTerrain')).toEqual([TERRAIN_URL, 1.5, 15, false, undefined]);
    map.setTerrain({ url: 'https://dem.example/{z}/{x}/{y}.png', encoding: 'mapbox' });

    const [url, , maxZoom, geoid, loader] = engine.last('setTerrain') ?? [];

    expect([url, maxZoom, geoid]).toEqual(['https://dem.example/{z}/{x}/{y}.png', 15, false]);
    expect(loader).toBeInstanceOf(Function);
  });

  test('atmosphere: colors as RGB 0-1, then the three blends', async () => {
    const { engine, map } = await create({ atmosphere: { skyColor: '#ff0000', fogGroundBlend: 0.25 } });
    const sky = engine.last('setAtmosphere')?.[0] as Float32Array;

    expect(sky).toBeInstanceOf(Float32Array);
    expect(sky.length).toBe(12);
    expect([...sky.slice(0, 3)]).toEqual([1, 0, 0]);
    expect(sky[9]).toBeCloseTo(0.6, 6);
    expect(sky[10]).toBeCloseTo(0.7, 6);
    expect(sky[11]).toBeCloseTo(0.25, 6);
    map.setAtmosphere(undefined);
    expect(engine.last('setAtmosphere')).toEqual([undefined]);
  });

  test('an unknown background color is black', async () => {
    const { engine, map } = await create();

    map.setBackground('not a color');
    expect(engine.last('setBackground')).toEqual([0, 0, 0]);
  });

  test('credits follow the basemap, hillshade and relief; former basemap names still work', async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      basemap: 'ign-plan',
      workers: false,
      attributionControl: { customAttribution: 'Mine' },
    });

    maps.push(map);

    const engine = map.engine as unknown as FakeEngine;
    const credits = (element: FakeElement): string | undefined =>
      element.className === 'isard-attrib-inner' ? element.innerHTML : element.children.map(credits).find(Boolean);

    expect(credits(container)).toBe(`${IGN_ATTRIBUTION} | Mine`);
    map.setBasemap('none');
    expect(credits(container)).toBe('Mine');
    map.setTerrain(true);
    expect(credits(container)).toBe(`${TERRAIN_TILES_ATTRIBUTION} | Mine`);
    // The IGN hillshade and terrain model: the IGN credits once
    map.setTerrain('ign');
    map.setBasemap('none', 0.4);
    expect(credits(container)).toBe(`${IGN_ATTRIBUTION} | Mine`);
    // A former name throws, naming the new one
    expect(() => map.setBasemap('ortho' as never)).toThrow("is now named 'ign-ortho'");
    map.setBasemap('ign-ortho');
    expect(String(engine.last('addRaster')?.[0])).toContain('ORTHOIMAGERY.ORTHOPHOTOS');
    expect((engine.last('setGlobeColor') as number[]).map((v) => Math.round(v * 255))).toEqual([10, 59, 89]);
  });

  test("a raster's credits while it is on the map; the Géoplateforme's rasters credit the IGN", async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, { basemap: 'none', workers: false });

    maps.push(map);

    const credits = (element: FakeElement): string | undefined =>
      element.className === 'isard-attrib-inner' ? element.innerHTML : element.children.map(credits).find(Boolean);
    const cadastre = map.addRaster(geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS'));

    expect(credits(container)).toBe(IGN_ATTRIBUTION);

    const engine = map.engine as unknown as FakeEngine;

    expect(String(engine.last('addRaster')?.[0])).toContain('BBOX={bbox}&WIDTH=256&HEIGHT=256');
    // Under the basemap's credits, which come first
    map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', attribution: 'Example' });
    map.setBasemap('ign-plan');
    expect(credits(container)).toBe(`${IGN_ATTRIBUTION} | Example`);
    map.setBasemap('none');
    cadastre.remove();
    expect(credits(container)).toBe('Example');
    // The same WMTS URL as the IGN's basemaps
    expect(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }).url).toBe(
      'https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE=normal&TILEMATRIXSET=PM' +
        '&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&FORMAT=image/jpeg',
    );
    // A Web Mercator set with some of its levels (LiDAR HD's): its deepest the layer's
    expect(geoplateformeWmts('IGNF_LIDAR-HD_CLASS', { matrixSet: 'PM_0_18' })).toMatchObject({ maxZoom: 18 });
    expect(() => geoplateformeWmts('X', { matrixSet: 'WGS84G' })).toThrow('wmtsGrid');
  });

  test("OpenFreeMap's and PLAN.IGN's styles credit their sources", async () => {
    const { styleAttribution, OPENFREEMAP_STYLES, PLAN_STYLES } = await import('../src/basemap/vectortiles.ts');

    expect(styleAttribution(OPENFREEMAP_STYLES.positron)).toBe(OPENFREEMAP_ATTRIBUTION);
    expect(OPENFREEMAP_ATTRIBUTION).toContain('OpenStreetMap');
    expect(styleAttribution(PLAN_STYLES.grey)).toBe(IGN_ATTRIBUTION);
    expect(styleAttribution('https://tiles.example/style.json')).toBeUndefined();
  });

  test("the Moon: its sphere, no atmosphere, none of the Earth's defaults", async () => {
    // The map's own defaults, not those of `create`
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      body: 'moon',
      workers: false,
      attributionControl: { customAttribution: 'NASA' },
    });

    maps.push(map);

    const engine = map.engine as unknown as FakeEngine;

    expect(engine.last('setBody')).toEqual([1737400, 0, undefined, -9200, 10800]);
    expect(engine.args('addRaster')).toEqual([]);
    expect(engine.last('setBackground')).toEqual([0, 0, 0]);
    expect((engine.last('setGlobeColor') as number[]).map((v) => Math.round(v * 255))).toEqual([0x77, 0x75, 0x6f]);
    expect(map.getCamera()).toEqual({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 });

    // The credits of the page only
    const credits = (element: FakeElement): FakeElement | undefined =>
      element.className === 'isard-attrib-inner' ? element : element.children.map(credits).find(Boolean);

    expect(credits(container)?.innerHTML).toBe('NASA');
    // NASA's LOLA model, from its image service in the Moon's Mercator, its altitudes left as served
    map.setTerrain(true);

    const [url, exaggeration, maxZoom, geoid] = engine.last('setTerrain') ?? [];

    expect([exaggeration, maxZoom, geoid]).toEqual([1, 8, false]);
    expect(url).toStartWith(
      'https://trek.nasa.gov/moon/trekarcgis/rest/services/LRO_LOLA_DEM_Global_128ppd_v04/ImageServer/exportImage?',
    );
    expect(url).toContain('format=bsq&pixelType=F32&size=256,256');
    expect(url).toEndWith('&bbox={bbox}');

    const wkt = JSON.parse(decodeURIComponent(/imageSR=([^&]+)/.exec(url as string)?.[1] ?? '')).wkt as string;

    expect(wkt).toContain('SPHEROID["S",1737400,0]');
    expect(wkt).toContain('PROJECTION["Mercator"]');
    // The braces of the WKT are escaped: only {bbox} is filled
    expect((url as string).match(/[{}]/g)).toEqual(['{', '}']);
    // A url of the page's own: its finest level 15 by default
    map.setTerrain({ url: 'https://moon.example/{z}/{x}/{y}.bil', exaggeration: 3 });
    expect(engine.last('setTerrain')).toEqual(['https://moon.example/{z}/{x}/{y}.bil', 3, 15, false, undefined]);
  });

  test('an ArcGIS image service gives raw altitudes in the Mercator of the body', async () => {
    const { engine, map } = await create({
      terrain: { url: 'https://dem.example/arcgis/rest/services/D/ImageServer/' },
    });

    expect(engine.last('setTerrain')).toEqual([
      'https://dem.example/arcgis/rest/services/D/ImageServer/exportImage?f=image&format=bsq&pixelType=F32' +
        '&size=256,256&bboxSR=3857&imageSR=3857&bbox={bbox}',
      1,
      15,
      false,
      undefined,
    ]);
    map.setTerrain({ url: 'https://dem.example/D/ImageServer?token=1' });
    expect(engine.last('setTerrain')?.[0]).toBe('https://dem.example/D/ImageServer?token=1');
  });

  test('another body: its radius and flattening, its atmosphere and color', async () => {
    const { engine } = await create({
      body: { radius: 3396190, flattening: 0.00589, atmosphere: true, color: '#c1440e' },
    });

    // The Earth's halo
    expect(engine.last('setBody')).toEqual([3396190, 0.00589, Float32Array.of(0.42, 0.66, 1, 1), -33961.9, 33961.9]);
    expect(engine.last('setGlobeColor')).toEqual([0xc1 / 255, 0x44 / 255, 0x0e / 255]);

    const { engine: sphere } = await create({ body: { radius: 1000 } });

    expect(sphere.last('setBody')).toEqual([1000, 0, undefined, -10, 10]);
    // No relief of its own: a url is needed
    await expect(create({ body: { radius: 1000 }, terrain: true })).rejects.toThrow(/needs a url/);

    const { engine: rough } = await create({ body: { radius: 1000, relief: [-50, 120] } });

    expect(rough.last('setBody')?.slice(3)).toEqual([-50, 120]);

    // A halo of its own color, its alpha the strength; none for what is not a color
    const { engine: tinted } = await create({ body: { radius: 1000, atmosphere: 'rgb(255 102 0 / 50%)' } });

    expect(tinted.last('setBody')).toEqual([1000, 0, Float32Array.of(1, 0.4, 0, 0.5), -10, 10]);

    const { engine: wrong } = await create({ body: { radius: 1000, atmosphere: 'dusty' } });

    expect(wrong.last('setBody')).toEqual([1000, 0, undefined, -10, 10]);
  });

  test("Mars: the sphere of its equatorial radius, a thin dusty halo, none of the Earth's defaults", async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, { body: 'mars', workers: false });

    maps.push(map);

    const engine = map.engine as unknown as FakeEngine;

    expect(engine.calls[0]).toEqual([
      'setBody',
      [3396190, 0, Float32Array.of(232 / 255, 168 / 255, 120 / 255, 0.6), -8300, 21300],
    ]);

    // Butterscotch, warmer and fainter than the Earth's blue
    const [r = 0, g = 0, b = 0, strength = 0] = (engine.last('setBody')?.[2] ?? []) as Float32Array;

    expect(r).toBeGreaterThan(g);
    expect(g).toBeGreaterThan(b);
    expect(strength).toBeLessThan(1);
    expect(engine.args('addRaster')).toEqual([]);
    expect(engine.last('setBackground')).toEqual([0, 0, 0]);
    expect((engine.last('setGlobeColor') as number[]).map((v) => Math.round(v * 255))).toEqual([0xb5, 0x71, 0x4a]);
    expect(map.getCamera()).toEqual({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 });
    // NASA's MOLA model, in the Mercator of Mars's sphere
    map.setTerrain({ exaggeration: 2 });

    const [url, exaggeration, maxZoom, geoid] = engine.last('setTerrain') ?? [];

    expect([exaggeration, maxZoom, geoid]).toEqual([2, 8, false]);
    expect(url).toStartWith(
      'https://trek.nasa.gov/mars/trekarcgis/rest/services/mola128_mola64_merge_90Nto90S_SimpleC_clon0/',
    );
    expect(decodeURIComponent(url as string)).toContain('SPHEROID[\\"S\\",3396190,0]');
  });

  test('an equirectangular raster is reprojected by a loader, one level finer in Web Mercator', async () => {
    const { engine, map } = await create();

    map.addRaster({ url: 'https://trek.example/{z}/{y}/{x}.jpg', grid: 'equirectangular', maxZoom: 8 });

    const [url, minZoom, maxZoom, , , size, loader] = engine.last('addRaster') ?? [];

    expect([url, minZoom, maxZoom, size]).toEqual(['https://trek.example/{z}/{y}/{x}.jpg', 1, 9, undefined]);
    expect(loader).toBeInstanceOf(Function);
    map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });
    expect(engine.last('addRaster')?.slice(2)).toEqual([19, 1, 1, undefined, undefined, true]);
  });

  test("the vector basemap's tiles are 512 pixels, or the size asked for", async () => {
    const warn = console.warn;

    // The style is not served here
    console.warn = () => undefined;
    try {
      const { engine: sharp } = await create({ basemap: 'osm-positron' });

      expect(sharp.last('addRaster')?.[5]).toBe(512);

      const { engine: light } = await create({ basemap: 'osm-positron', basemapTileSize: 256 });

      expect(light.last('addRaster')?.[5]).toBe(256);
      // The styles failed meanwhile
      await new Promise((resolve) => setTimeout(resolve, 5));
    } finally {
      console.warn = warn;
    }
  });

  test('the relief and the reprojected rasters are decoded by the workers of the map, or in the page without', async () => {
    const sent: { type: string; id: number }[] = [];

    class RecordingWorker {
      onmessage: ((event: { data: unknown }) => void) | undefined;
      postMessage(message: { type: string; id: number }) {
        sent.push(message);

        const answer =
          message.type === 'heights' ? { heights: Float32Array.of(1) } : { image: { width: 256, height: 256 } };

        queueMicrotask(() => this.onmessage?.({ data: { id: message.id, ...answer } }));
      }
      terminate() {}
    }

    const restoreWorkers = setGlobals({ Worker: RecordingWorker, OffscreenCanvas: class {} });
    const signal = new AbortController().signal;

    try {
      const { map, engine } = await create({ workers: 2, terrain: true });
      const terrain = engine.last('setTerrain')?.[4] as (...a: unknown[]) => Promise<Float32Array | null>;

      expect(await terrain(3, 4, 5, signal)).toEqual(Float32Array.of(1));

      const url = TERRAIN_TILES.url.replace('{z}', '3').replace('{x}', '4').replace('{y}', '5');

      expect(sent[0]).toMatchObject({ type: 'heights', url, encoding: 'terrarium', floor: 0 });
      map.addRaster({ url: 'https://trek.example/{z}/{y}/{x}.jpg', grid: 'equirectangular', maxZoom: 8 });

      const raster = engine.last('addRaster')?.[6] as (...a: unknown[]) => Promise<unknown>;

      expect(await raster(3, 1, 1, signal)).toEqual({ width: 256, height: 256 });

      // Planned here (level 4 around 74° N, as in the old strips: z - 1 and two levels finer there), drawn by a worker
      // from the source tiles under the Mercator tile
      const { job } = sent.at(-1) as unknown as { job: { size: number; sources: { url: string }[] } };

      expect(sent.at(-1)).toMatchObject({ type: 'reproject', job: { size: 256, n: 16 } });

      const rows = [0, 1, 2].flatMap((row) => [4, 5, 6, 7].map((col) => `https://trek.example/4/${row}/${col}.jpg`));

      expect(job.sources.map((s) => s.url)).toEqual(rows);
      // Without workers: fetched in the page
      sent.length = 0;
      fetchMock.mockClear();

      const { engine: alone } = await create({ workers: false, terrain: true });
      const local = alone.last('setTerrain')?.[4] as (...a: unknown[]) => Promise<Float32Array | null>;

      // The fetched bytes are no PNG (and the test has no createImageBitmap): a rejection, the engine retries
      await expect(local(3, 4, 5, signal)).rejects.toThrow();
      expect(fetchMock.mock.calls.map(([u]) => u)).toEqual([url]);
      expect(sent).toEqual([]);
    } finally {
      restoreWorkers();
    }
  });

  test('an unknown basemap throws, before anything is created or removed', async () => {
    await expect(create({ basemap: 'nope' as never })).rejects.toThrow("isard: unknown basemap 'nope'");

    const { map, engine } = await create({ basemap: 'ign-plan' });

    expect(() => map.setBasemap('plan-ortho' as never)).toThrow("isard: unknown basemap 'plan-ortho'");
    expect(engine.args('removeLayer')).toEqual([]);
  });

  test('a PNG encoding of the relief takes a tile URL: an image service or a {bbox} throws', async () => {
    const { map } = await create();

    expect(() => map.setTerrain({ url: 'https://dem.example/ImageServer', encoding: 'terrarium' })).toThrow(
      "isard: the 'terrarium' terrain encoding takes a tile URL with {z}, {x} and {y}",
    );
    expect(() => map.setTerrain({ url: 'https://dem.example/wms?BBOX={bbox}', encoding: 'mapbox' })).toThrow(
      "the 'mapbox' terrain encoding",
    );
    expect(() => map.setTerrain({ url: 'https://dem.example/wms?BBOX={bbox}' })).not.toThrow();
  });

  test("NASA's relief of the Moon and Mars is credited; a relief of the application's is not", async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      body: 'moon',
      terrain: true,
      workers: false,
    });

    maps.push(map);

    const credits = (element: FakeElement): string | undefined =>
      element.className === 'isard-attrib-inner' ? element.innerHTML : element.children.map(credits).find(Boolean);

    expect(credits(container)).toBe(BODY_TERRAINS.moon.attribution);
    expect(credits(container)).toContain('LOLA terrain model, NASA/GSFC/MIT');
    map.setTerrain({ url: 'https://dem.example/ImageServer' });
    expect(credits(container) ?? '').toBe('');

    const mars = await create({ body: 'mars', terrain: true, attributionControl: true });

    expect(credits(mars.container)).toContain('MOLA terrain model, NASA/JPL/GSFC');
  });

  test('setMinZoom and setMaxZoom keep the other end', async () => {
    const { engine, map } = await create({ minZoom: 2, maxZoom: 18 });

    map.setMinZoom(4);
    expect(engine.last('setZoomRange')).toEqual([4, 18]);
    map.setMaxZoom(10);
    expect(engine.last('setZoomRange')).toEqual([4, 10]);
  });
});

describe('lines in space', () => {
  const path = (coordinates: Position[]): Feature => ({
    type: 'Feature',
    geometry: { type: 'LineString', coordinates },
    properties: {},
  });

  test("each point's third coordinate sent as its height, above the ground or the sea; none on the ground", async () => {
    const { map, engine } = await create();
    const measure = map.addLines({
      data: path([
        [2.32, 48.84, 210],
        [2.321, 48.841],
      ]),
      altitudeReference: 'ground',
    });

    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(210, 0), false]);
    map.addLines({ data: path([[2.3, 48.8, 35]]), altitudeReference: 'sea' });
    expect(engine.last('addLines')?.slice(4)).toEqual([Float64Array.of(35), true]);
    map.addLines({ data: path([[2.3, 48.8, 35]]) });
    expect(engine.last('addLines')?.slice(4)).toEqual([undefined, false]);
    // New points keep the layer in space
    measure.setData(
      path([
        [2.32, 48.84, 100],
        [2.321, 48.841, 50],
      ]),
    );
    expect(engine.last('setLines')?.slice(4)).toEqual([Float64Array.of(100, 50), false]);
  });
});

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

  test('keyboard: false keeps the gestures, not the keys', async () => {
    const { map, container } = await create({ keyboard: false });
    const canvas = canvasOf(map);

    expect(canvas.getAttribute('role')).toBe('region');
    expect(canvas.getAttribute('aria-label')).toBe('Map');
    expect(canvas.tabIndex).toBe(-1);
    expect(container.listeners.get('keydown')?.size ?? 0).toBe(0);
    expect(canvas.listeners.get('pointerdown')?.size).toBe(1);
  });

  test('a map that is not interactive takes no key whatever the keyboard option', async () => {
    const { map, container } = await create({ interactive: false, keyboard: true });

    expect(canvasOf(map).getAttribute('role')).toBe('region');
    expect(canvasOf(map).tabIndex).toBe(-1);
    expect(container.listeners.get('keydown')?.size ?? 0).toBe(0);
    expect(canvasOf(map).listeners.get('pointerdown')?.size ?? 0).toBe(0);
  });
});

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
    const render = mock(() => {});

    map.on('render', render);
    map.on('move', () => {
      throw new Error('in a frame');
    });
    map.setCamera({ zoom: 3 });
    frames.run();
    expect(reported.length).toBe(1);
    map.requestRender();
    frames.flush();
    expect(engine.args('render').length).toBeGreaterThan(0);
    expect(render).toHaveBeenCalled();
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

describe('camera', () => {
  test('fitBounds: the engine frames the box (its altitudes, the padding by side); a jump, an ease or a flight', async () => {
    const { map, engine } = await create();

    map.setCamera({ center: [0, 0], zoom: 3, pitch: 40, bearing: 10 });
    map.fitBounds({ bounds: [2, 48, 3, 49], bottom: -10, top: 25 }, { padding: { top: 100 }, duration: 0 });
    expect(engine.last('fitCamera')).toEqual([
      Float64Array.of(2, 48, 3, 49),
      -10,
      25,
      Float64Array.of(100, 0, 0, 0),
      40,
      10,
    ]);
    expect(map.getCamera()).toMatchObject({ center: [2.5, 48.5], zoom: 15, pitch: 40, bearing: 10 });

    // A ground box, at another pitch, no closer than maxZoom, eased to
    map.fitBounds([4, 44, 5, 45], { pitch: 0, maxZoom: 12, duration: 100 });
    expect(engine.last('fitCamera')?.slice(1, 4)).toEqual([0, 0, Float64Array.of(40, 40, 40, 40)]);
    frames.flush(50, performance.now() + 1000);
    expect(map.getCamera()).toMatchObject({ center: [4.5, 44.5], zoom: 12, pitch: 0 });

    expect(() => map.fitBounds([5, 44, 4, 45])).toThrow('fitBounds needs a box');
  });

  test('setCamera merges a partial camera', async () => {
    const { map } = await create({ center: [1, 2], zoom: 3, pitch: 10, bearing: 20 });

    map.setCamera({ zoom: 6 });
    expect(map.getCamera()).toEqual({ center: [1, 2], zoom: 6, pitch: 10, bearing: 20 });
  });

  test('getBounds: the engine bounds, the whole world if it gives none', async () => {
    const { map, engine } = await create();

    expect(map.getBounds()).toEqual([1, 2, 3, 4]);
    engine.boundsValue = new Float64Array(0);
    expect(map.getBounds()).toEqual([-180, -85, 180, 85]);
  });

  test('easeTo turns the short way and ends on the camera asked for', async () => {
    const { map, engine } = await create({ bearing: 350 });

    map.easeTo({ bearing: 10, zoom: 15 }, 100);
    expect(engine.last('preload')).toEqual([2.4246, 48.8457, 15, 0, 10]);

    const start = performance.now();

    frames.run(start + 50);

    const middle = map.getCamera();

    // From 350 through 0: past 350, not down through 180
    expect(middle.bearing > 350 || middle.bearing < 10).toBe(true);
    expect(middle.zoom).toBeGreaterThan(13);
    expect(middle.zoom).toBeLessThan(15);
    frames.flush(50, start + 1000);

    const end = map.getCamera();

    expect(end.zoom).toBe(15);
    expect(((end.bearing % 360) + 360) % 360).toBeCloseTo(10, 9);
    expect(engine.args('clearPreload').length).toBeGreaterThan(0);
  });

  test('easeTo with no duration jumps at the next frame', async () => {
    const { map } = await create();

    map.easeTo({ center: [10, 20] }, { duration: 0 });
    frames.run();
    expect(map.getCamera().center).toEqual([10, 20]);
  });

  test('a new animation replaces the running one and drops its preload', async () => {
    const { map, engine } = await create();

    map.easeTo({ zoom: 5 }, 1000);

    const cleared = engine.args('clearPreload').length;

    map.easeTo({ zoom: 7 }, 0);
    expect(engine.args('clearPreload').length).toBe(cleared + 1);
    frames.flush();
    expect(map.getCamera().zoom).toBe(7);
  });

  test('flyTo zooms out on a long move and ends on the camera asked for', async () => {
    const { map } = await create({ center: [2, 48], zoom: 12 });

    // The clock read before the flight starts: at most half of it has gone by at start + 500, however slow the machine
    const start = performance.now();

    map.flyTo({ center: [-74, 40.7], zoom: 12, pitch: 40 }, { duration: 1000 });
    frames.run(start + 500);
    expect(map.getCamera().zoom).toBeLessThan(8);
    frames.flush(50, start + 2000);

    const end = map.getCamera();

    expect(end.zoom).toBe(12);
    expect(end.pitch).toBeCloseTo(40, 9);
    expect(end.center[0]).toBeCloseTo(-74, 6);
    expect(end.center[1]).toBeCloseTo(40.7, 6);
  });

  test('flyTo crosses the antimeridian the short way', async () => {
    const { map } = await create({ center: [170, 0], zoom: 4 });

    map.flyTo({ center: [-170, 0] }, { duration: 1000 });

    const start = performance.now();

    [100, 300, 500, 700, 900].forEach((t) => {
      frames.run(start + t);

      const lon = map.getCamera().center[0];

      expect(Math.abs(lon)).toBeGreaterThan(165);
    });
    frames.flush(50, start + 2000);
    expect(map.getCamera().center[0]).toBeCloseTo(-170, 6);
  });

  test('flyTo without a move on the ground is a plain zoom', async () => {
    const { map } = await create({ center: [2, 48], zoom: 10 });

    map.flyTo({ zoom: 14 }, { duration: 1000 });

    const start = performance.now();

    frames.run(start + 500);

    const middle = map.getCamera();

    expect(middle.center[0]).toBeCloseTo(2, 9);
    expect(middle.zoom).toBeGreaterThan(10);
    expect(middle.zoom).toBeLessThan(14);
    frames.flush(50, start + 2000);
    expect(map.getCamera().zoom).toBe(14);
  });
});

describe('defaultEasing', () => {
  test('clamped to 0 and 1 at the ends', () => {
    expect(defaultEasing(0)).toBe(0);
    expect(defaultEasing(1)).toBe(1);
    expect(defaultEasing(-1)).toBe(0);
    expect(defaultEasing(2)).toBe(1);
  });

  test("CSS's ease curve: fast then slow, increasing", () => {
    // cubic-bezier(0.25, 0.1, 0.25, 1) at 0.5
    expect(defaultEasing(0.5)).toBeCloseTo(0.8024, 3);
    Array.from({ length: 100 }, (_, i) => i + 1).reduce((previous, i) => {
      const v = defaultEasing(i / 100);

      expect(v).toBeGreaterThanOrEqual(previous);

      return v;
    }, 0);
  });
});

describe('layers', () => {
  test("a raster's style: either value alone keeps the other", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', opacity: 0.8, saturation: 0.5 });

    raster.setStyle({ opacity: 0.3 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0.5]);
    raster.setStyle({ saturation: 0 });
    expect(engine.last('setRasterStyle')).toEqual([raster.id, 0.3, 0]);
  });

  test('a raster draped on 3D Tiles: its id, faces and opacity sent, none once taken away; a raster off the ground', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });

    expect(engine.last('addRaster')?.[7]).toBe(false);

    const tiles = map.addTiles3d({ url: 't.json', drape: { raster, opacity: 0.5 } });

    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, false, 0.5]);
    tiles.setDrape({ raster, faces: 'all' });
    expect(engine.last('setDrape')).toEqual([tiles.id, raster.id, true, 1]);
    tiles.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([tiles.id, undefined, false, 1]);
  });

  test('a raster draped on extrusions: on the roofs by default, every face, none; not in the style', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const blocks = map.addExtrusions({ data: [], drape: { raster } });

    expect(engine.last('setDrape')).toEqual([blocks.id, raster.id, false, 1]);
    blocks.setDrape({ raster, faces: 'all', opacity: 0.4 });
    expect(engine.last('setDrape')).toEqual([blocks.id, raster.id, true, 0.4]);
    blocks.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([blocks.id, undefined, false, 1]);
  });

  test('a raster draped on models: on the faces looking up by default, every face, none', async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const models = map.addModels({ url: 'm.glb', instances: [{ lonLat: [2.35, 48.85] }], drape: { raster } });

    expect(engine.last('setDrape')).toEqual([models.id, raster.id, false, 1]);
    models.setDrape({ raster, faces: 'all', opacity: 0.6 });
    expect(engine.last('setDrape')).toEqual([models.id, raster.id, true, 0.6]);
    models.setDrape(undefined);
    expect(engine.last('setDrape')).toEqual([models.id, undefined, false, 1]);
  });

  test("a raster draped on a vector tiles layer's buildings: on its 3D buildings too", async () => {
    const { map, engine } = await create();
    const raster = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', ground: false });
    const city = map.addVectorLayer();
    const buildings3d = map.addTiles3d({ url: 't.json' });

    city.buildings3d = buildings3d;
    city.setDrape({ raster });
    expect(engine.args('setDrape').slice(-2)).toEqual([
      [city.id, raster.id, false, 1],
      [buildings3d.id, raster.id, false, 1],
    ]);
  });

  test('map.add: a layer by its type and options, the same as its add… method; an unknown type throws', async () => {
    const { map, engine } = await create();
    const fills = map.add({ type: 'fills', data: [], color: '#ff0000' });
    const lines = map.add({ type: 'lines', data: [], before: fills });

    expect(engine.args('addFills').length + engine.args('addLines').length).toBe(2);

    const order = (map as unknown as { layers: unknown[] }).layers;

    expect(order.indexOf(lines)).toBeLessThan(order.indexOf(fills));
    expect(() => map.add({ type: 'nothing' } as never)).toThrow('no layer of type nothing');
  });

  test('a preset under the options given', async () => {
    const { map, engine } = await create({ preset: 'ign-3d', pitch: 20 });

    expect(map.getCamera().pitch).toBe(20);
    // The preset's relief (the IGN's), its basemap overridden by the test's 'none'
    expect(String(engine.last('setTerrain')?.[0])).toContain('geopf');
  });

  test('a removed layer is removed once', async () => {
    const { map, engine } = await create();
    const line = map.addLines({ data: [] });

    line.remove();
    line.remove();
    expect(engine.args('removeLayer').length).toBe(1);
  });

  test('vector tiles: none on a destroyed map (their workers would never stop)', async () => {
    const { map } = await create();

    map.destroy();
    expect(() => map.vectorTiles({ style: { version: 8, sources: {}, layers: [] } })).toThrow('destroyed');
  });

  test('vector tiles: a removed labels layer is forgotten; destroy removes the layers still there', async () => {
    const { map, engine } = await create();
    const internals = map as unknown as { onTop: Set<unknown>; vectorSets: Set<unknown> };
    const tiles = map.vectorTiles({
      style: { version: 8, sources: { v: { type: 'vector', tiles: ['https://t/{z}/{x}/{y}'] } }, layers: [] },
    });
    const raster = tiles.raster();
    const labels = tiles.labels();
    const other = tiles.raster();

    expect(internals.onTop.has(labels)).toBe(true);
    labels.remove();
    expect(internals.onTop.size).toBe(0);
    other.remove();

    const removed = engine.args('removeLayer').length;
    const id = raster.id;

    tiles.remove();
    // Only the raster still on the map
    expect(engine.args('removeLayer').slice(removed)).toEqual([[id]]);
    expect(internals.vectorSets.size).toBe(0);
  });
});

describe('networks', () => {
  const nodes = Float64Array.of(0, 0, 1, 1, 2, 2);
  const costs = new Float32Array(3);

  test('nodes must be pairs, edges pairs of existing nodes', async () => {
    const { map } = await create();

    expect(() => map.addNetwork({ nodes: Float64Array.of(0, 0, 1), edges: Uint32Array.of(0, 1), costs })).toThrow(
      'network nodes must be lon, lat pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 2), costs })).toThrow(
      'network edges must be node index pairs (length 3)',
    );
    expect(() => map.addNetwork({ nodes, edges: Uint32Array.of(0, 1, 1, 3), costs })).toThrow(
      'network edge 1 refers to node 3, of 3 nodes',
    );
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

describe('flow layers', () => {
  test('the field and the style sent; a step each animation frame while it plays, none paused', async () => {
    const { map, engine } = await create();
    const field = {
      width: 2,
      height: 2,
      u: [1, 2, 3, 4],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    };
    const wind = map.addFlow({
      field,
      particles: 5000,
      colors: [
        [0, '#000000'],
        [10, '#ffffff'],
      ],
    });
    const [, width, height, u, , bounds] = engine.last('setFlowField') ?? [];
    const [, speeds, colors] = engine.last('setFlowStyle') ?? [];
    const numbers = (a: unknown) => [...(a as Iterable<number>)];

    expect(engine.last('addFlow')).toEqual([5000, 24]);
    expect([width, height, numbers(u), numbers(bounds)]).toEqual([2, 2, [1, 2, 3, 4], [2, 48, 3, 49]]);
    expect(numbers(speeds)).toEqual([0, 10]);
    expect(numbers(colors)).toEqual([0, 0, 0, 1, 1, 1, 1, 1]);

    // A step each frame, by the time since the last
    const steps = engine.args('stepFlow').length;

    frames.run(1000);
    frames.run(1020);
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    expect(engine.last('stepFlow')?.[1]).toBeCloseTo(0.02, 6);
    // Paused: none, but a step asked for
    wind.pause();
    frames.flush();
    expect(engine.args('stepFlow').length).toBe(steps + 2);
    wind.step(0.5);
    expect(engine.last('stepFlow')?.[1]).toBe(0.5);
    expect(wind.playing).toBe(false);
    wind.remove();
  });

  test("a model's hours: the two fields around the time sent, mixed by how far between them", async () => {
    const { map, engine } = await create();
    const hour = (u: number) => ({
      width: 2,
      height: 2,
      u: [u, u, u, u],
      v: [0, 0, 0, 0],
      bounds: [2, 48, 3, 49] as [number, number, number, number],
    });
    const wind = map.addFlow({
      fields: [
        { time: 3_600_000, field: hour(2) },
        { time: 0, field: hour(1) },
        { time: 7_200_000, field: hour(3) },
      ],
      time: 1_800_000,
      playing: false,
    });
    const first = (a: unknown[] | undefined, k = 3) => (a?.[k] as Float32Array | undefined)?.[0];
    const length = (a: unknown[] | undefined) => (a?.[1] as Float32Array | undefined)?.length;

    // Sorted by time: halfway between the first two
    expect(first(engine.last('setFlowField'))).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(2);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Within the same two: only the blend
    const sent = engine.args('setFlowField').length;

    wind.setTime(2_700_000);
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.75);
    // Between the next two: the next hour already on the engine becomes its field, only the one after it sent
    wind.setTime(new Date(5_400_000));
    expect(engine.args('setFlowField').length).toBe(sent);
    expect(engine.args('promoteFlowNext').length).toBe(1);
    expect(first(engine.last('setFlowNext'), 1)).toBe(3);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0.5);
    // Past the last: its field alone
    wind.setTime(9_000_000);
    expect(engine.args('promoteFlowNext').length).toBe(2);
    expect(length(engine.last('setFlowNext'))).toBe(0);
    expect(engine.last('setFlowBlend')?.[1]).toBe(0);
    wind.remove();
  });
});

describe('the clipping volume', () => {
  const section = new Float32Array([217 / 255, 207 / 255, 193 / 255]);

  test('a box given to the engine: its foot, size, heading, what it cuts, its sections; cleared; set again in a new engine', async () => {
    const { map, engine } = await create();

    map.setClipVolume({ shape: 'box', position: [2, 48], altitude: 3, width: 10, length: 20, height: 4, heading: 30 });
    expect(engine.last('setClipVolume')).toEqual([
      Float64Array.of(2, 48, 3, 10, 20, 4, 30, 1, 1, 0),
      new Float64Array(),
      section,
    ]);
    map.setClipVolume({
      shape: 'box',
      position: [2, 48],
      width: 10,
      length: 20,
      height: 4,
      cut: 'outside',
      altitudeReference: 'sea',
      sectionColor: null,
    });
    expect(engine.last('setClipVolume')).toEqual([
      Float64Array.of(2, 48, 0, 10, 20, 4, 0, 0, 0, 0),
      new Float64Array(),
      new Float32Array(),
    ]);
    expect(map.getClipVolume()?.cut).toBe('outside');

    canvasOf(map).dispatch('webglcontextlost');
    await restoreContext(map);
    expect((map.engine as unknown as FakeEngine).last('setClipVolume')?.[0]).toEqual(
      Float64Array.of(2, 48, 0, 10, 20, 4, 0, 0, 0, 0),
    );

    map.setClipVolume(undefined);
    expect((map.engine as unknown as FakeEngine).args('clearClipVolume')).toHaveLength(1);
    expect(map.getClipVolume()).toBeUndefined();
  });

  test("a cylinder: its diameter; a polygon: its vertices' mean its foot, the vertices in metres east and north of it", async () => {
    const { map, engine } = await create();
    const metre = 111319.49;

    map.setClipVolume({ shape: 'cylinder', position: [2, 48], radius: 6, height: 10 });
    expect(engine.last('setClipVolume')?.[0]).toEqual(Float64Array.of(2, 48, 0, 12, 12, 10, 0, 1, 1, 1));

    map.setClipVolume({
      shape: 'polygon',
      polygon: [
        [0, 0],
        [10 / metre, 0],
        [0, 10 / metre],
      ],
      height: 5,
    });

    const [values, polygon] = engine.last('setClipVolume') ?? [];
    const foot = 10 / metre / 3;

    expect(values).toEqual(Float64Array.of(foot, foot, 0, 0, 0, 5, 0, 1, 1, 2));
    expect(Array.from(polygon as Float64Array).map((m) => Math.round(m * 1000) / 1000)).toEqual(
      [-10 / 3, -10 / 3, 20 / 3, -10 / 3, -10 / 3, 20 / 3].map((m) => Math.round(m * 1000) / 1000),
    );
  });

  test("a box's handles: a face dragged out widens it, the opposite face kept; each change told; gone without them", async () => {
    const { map, engine, container } = await create();
    // A metre a pixel at the equator, up the screen as it rises
    const metre = 111319.49;

    engine.projecting = (lon, lat, height) => [400 + lon * metre, 300 - lat * metre - height];
    map.setClipVolume({ shape: 'box', position: [0, 0], width: 20, length: 10, height: 4, handles: true });

    const overlay = container.children.find((c) => c.className === 'isard-overlay');
    const handles = overlay?.children.find((c) => c.className === 'isard-clipvolume');
    const discs = handles?.children[0]?.children.filter((c) => c.tagName === 'circle') ?? [];
    // The east face's disc: half the width east of the foot, half-way up
    const east = discs[1];
    const told: unknown[] = [];

    map.on('clipvolume', (volume) => told.push(volume));
    // Four faces, the top and the bottom, the middle
    expect(discs).toHaveLength(7);
    expect(Number(east?.getAttribute('cx'))).toBeCloseTo(410, 4);
    expect(Number(east?.getAttribute('cy'))).toBeCloseTo(298, 4);

    const event = (x: number, y: number) => ({
      button: 0,
      buttons: 1,
      clientX: x,
      clientY: y,
      pointerId: 1,
      stopPropagation() {},
    });

    east?.dispatch('pointerdown', event(410, 298));
    east?.dispatch('pointermove', event(414, 298));
    east?.dispatch('pointerup', event(414, 298));

    const box = map.getClipVolume();

    expect(box?.shape === 'box' && box.width).toBeCloseTo(24, 6);
    // Its center 2 m east: its west face where it was
    expect(box?.shape === 'box' && box.position[0] * metre).toBeCloseTo(2, 6);
    expect(told).toHaveLength(1);
    // A move with no button held: the drag over
    east?.dispatch('pointerdown', event(412, 298));
    east?.dispatch('pointermove', { ...event(420, 298), buttons: 0 });
    east?.dispatch('pointermove', event(430, 298));
    expect(told).toHaveLength(1);

    map.setClipVolume({ shape: 'box', position: [0, 0], width: 20, length: 10, height: 4 });
    expect(overlay?.children.some((c) => c.className === 'isard-clipvolume')).toBe(false);
  });

  test("a cylinder's rim and a polygon's vertex dragged: its radius, the vertex moved on the ground", async () => {
    const { map, engine, container } = await create();
    const metre = 111319.49;

    engine.projecting = (lon, lat, height) => [400 + lon * metre, 300 - lat * metre - height];

    const discs = () =>
      container.children
        .find((c) => c.className === 'isard-overlay')
        ?.children.find((c) => c.className === 'isard-clipvolume')
        ?.children[0]?.children.filter((c) => c.tagName === 'circle') ?? [];
    const event = (x: number, y: number) => ({
      button: 0,
      buttons: 1,
      clientX: x,
      clientY: y,
      pointerId: 1,
      stopPropagation() {},
    });

    map.setClipVolume({ shape: 'cylinder', position: [0, 0], radius: 5, height: 4, handles: true });

    // The rim, the top and the bottom, the middle
    const [rim] = discs();

    expect(discs()).toHaveLength(4);
    rim?.dispatch('pointerdown', event(405, 298));
    rim?.dispatch('pointermove', event(408, 298));
    rim?.dispatch('pointerup', event(408, 298));
    const cylinder = map.getClipVolume();

    expect(cylinder?.shape === 'cylinder' && cylinder.radius).toBeCloseTo(8, 6);

    map.setClipVolume({
      shape: 'polygon',
      polygon: [
        [0, 0],
        [1e-4, 0],
        [0, 1e-4],
      ],
      height: 4,
      handles: true,
    });

    const [first] = discs();

    // Three vertices, the top and the bottom, the middle; the ground under the pointer (x / 10, y / 10) degrees
    expect(discs()).toHaveLength(6);
    first?.dispatch('pointerdown', event(400, 300));
    first?.dispatch('pointermove', event(401, 300));
    first?.dispatch('pointerup', event(401, 300));

    const polygon = map.getClipVolume();

    // The metres east the ground moved under the pointer (a tenth of a degree at 30° north), at the vertex's latitude
    expect(polygon?.shape === 'polygon' && polygon.polygon[0]?.[0]).toBeCloseTo(0.1 * Math.cos(Math.PI / 6), 6);
    expect(polygon?.shape === 'polygon' && polygon.polygon[1]).toEqual([1e-4, 0]);
  });
});
