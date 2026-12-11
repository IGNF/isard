/** The map's options as the engine gets them: defaults, quality, terrain, bodies, basemaps and their credits, zoom range */
import { describe, expect, test } from 'bun:test';
import { FakeElement, type FakeEngine, setGlobals, TERRAIN_CREDITS } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { GeoMap, create, canvasOf, maps } = await mapHarness();
const { memoryBudget, tilesCacheBudget } = await import('../../src/map/engine-settings.ts');
const { geoplateformeWms, geoplateformeWmts } = await import('../../src/cartography/geoplateforme.ts');
const { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION } = await import('../../src/cartography/basemaps.ts');

describe('options', () => {
  test('GPU timing: none on a device without timestamp-query; its flat timings read as parts, the layers as handles, a part of several passes summed', async () => {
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

    // A part timed in several passes (a layer's passes off the frame, its draws in the frame's): their sum, where it
    // came first
    fake.gpuTimings = () => Float64Array.of(8, 2, lines.id, 3, 1, -1, 1.5, 2, lines.id, 0.5);
    expect(map.gpuTimings()).toEqual({
      frame: 8,
      ms: 5,
      parts: [
        { part: 'layer', ms: 3.5, layer: lines },
        { part: 'ground', ms: 1.5 },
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
    // The tiles kept on the CPU: 256 MB elsewhere, as given, none with 0
    expect((await create()).engine.last('setTilesCacheBudget')).toEqual([256 * 2 ** 20]);
    expect((await create({ tilesCache: 100 })).engine.last('setTilesCacheBudget')).toEqual([100 * 2 ** 20]);
    expect((await create({ tilesCache: 0 })).engine.last('setTilesCacheBudget')).toEqual([0]);

    // 256 on a touch screen
    const media = globalThis.matchMedia;

    globalThis.matchMedia = ((query: string) => ({ matches: query === '(pointer: coarse)' })) as typeof matchMedia;
    try {
      expect(memoryBudget('auto')).toBe(256 * 2 ** 20);
      expect(memoryBudget(512)).toBe(512 * 2 ** 20);
      expect(tilesCacheBudget('auto')).toBe(64 * 2 ** 20);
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
    expect(engine.last('setTerrain')).toEqual([undefined, []]);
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
    expect(engine.last('setTerrain')).toEqual(['{"exaggeration":2}', []]);
    expect(map.getCamera()).toMatchObject({ center: [5, 45], zoom: 8 });
  });

  test('terrain: the options sent as JSON, the exaggeration with them; setTerrain(false) removes it', async () => {
    const { engine, map } = await create({ terrain: true });

    // Every default: the engine resolves the preset
    expect(engine.last('setTerrain')).toEqual(['true', []]);
    map.setTerrain('ign');
    expect(engine.last('setTerrain')).toEqual(['"ign"', []]);
    map.setTerrain({ model: 'ign', exaggeration: 1.5, geoid: false });
    expect(engine.last('setTerrain')).toEqual(['{"model":"ign","exaggeration":1.5,"geoid":false}', []]);
    map.setTerrain({ url: 'https://dem.example/{z}/{x}/{y}.png', encoding: 'mapbox' });
    expect(engine.last('setTerrain')).toEqual([
      '{"url":"https://dem.example/{z}/{x}/{y}.png","encoding":"mapbox"}',
      [],
    ]);
    map.setTerrain(false);
    expect(engine.last('setTerrain')).toEqual([undefined, []]);
  });

  test('terrain COGs: read by a loader of the page named by index, the same for the same file', async () => {
    const { engine, map } = await create({ terrain: { url: 'https://dem.example/dem.tif' } });
    const [options, loaders] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(options as string)).toEqual({ url: 'https://dem.example/dem.tif', format: 'cog', loader: 0 });
    expect(loaders).toHaveLength(1);
    expect((loaders as unknown[])[0]).toBeInstanceOf(Function);

    // Only the exaggeration changed: the same function, so the engine keeps its tiles
    map.setTerrain({ url: 'https://dem.example/dem.tif', exaggeration: 2 });

    const [again, againLoaders] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(again as string).exaggeration).toBe(2);
    const [loader] = againLoaders as unknown[];
    const [first] = loaders as unknown[];
    expect(loader).toBe(first);
  });

  test('terrain sources: each COG given the index of its loader, the others sent as they are', async () => {
    const sources = [
      { model: 'terrain-tiles' as const },
      { url: 'https://dem.example/a.tif', bounds: [-5, 41, 10, 51] as [number, number, number, number] },
      { height: 20, mode: 'subtract' as const },
      { url: 'https://dem.example/b', format: 'cog' as const },
    ];
    const { engine, map } = await create({ terrain: { sources, exaggeration: 3 } });
    const [options, loaders] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(options as string)).toEqual({
      exaggeration: 3,
      sources: [
        { model: 'terrain-tiles' },
        { url: 'https://dem.example/a.tif', bounds: [-5, 41, 10, 51], format: 'cog', loader: 0 },
        { height: 20, mode: 'subtract' },
        { url: 'https://dem.example/b', format: 'cog', loader: 1 },
      ],
    });
    expect(loaders).toHaveLength(2);

    // The credits are the engine's, as it returned them
    expect(map.attributions()).toContain(TERRAIN_CREDITS);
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
    // The relief's credits are those the engine returns
    map.setTerrain(true);
    expect(credits(container)).toBe(`${TERRAIN_CREDITS} | Mine`);
    map.setTerrain(false);
    expect(credits(container)).toBe('Mine');
    // The IGN hillshade: the IGN credits once
    map.setBasemap('none', 0.4);
    expect(credits(container)).toBe(`${IGN_ATTRIBUTION} | Mine`);
    // A former name throws, naming the new one
    expect(() => map.setBasemap('ortho' as never)).toThrow("is now named 'ign-ortho'");
    map.setBasemap('ign-ortho');
    expect(String(engine.last('addRaster')?.[0])).toContain('ORTHOIMAGERY.ORTHOPHOTOS');
    expect((engine.last('setGlobeColor') as number[]).map((v) => Math.round(v * 255))).toEqual([10, 59, 89]);
  });

  test('a relief given at creation shows its credits, with no layer added after', async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      basemap: 'none',
      terrain: true,
      workers: false,
    });

    maps.push(map);

    const credits = (element: FakeElement): string | undefined =>
      element.className === 'isard-attrib-inner' ? element.innerHTML : element.children.map(credits).find(Boolean);

    expect(credits(container)).toBe(TERRAIN_CREDITS);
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
    const { styleAttribution, OPENFREEMAP_STYLES, PLAN_STYLES } = await import('../../src/cartography/vectortiles.ts');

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
    // The body's own relief is the engine's to resolve: only `true` is sent
    map.setTerrain(true);
    expect(engine.last('setTerrain')).toEqual(['true', []]);
    map.setTerrain({ url: 'https://moon.example/{z}/{x}/{y}.bil', exaggeration: 3 });
    expect(engine.last('setTerrain')).toEqual(['{"url":"https://moon.example/{z}/{x}/{y}.bil","exaggeration":3}', []]);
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
    map.setTerrain({ exaggeration: 2 });
    expect(engine.last('setTerrain')).toEqual(['{"exaggeration":2}', []]);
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

  test('the reprojected rasters are drawn by the workers of the map', async () => {
    const sent: { type: string; id: number }[] = [];

    class RecordingWorker {
      onmessage: ((event: { data: unknown }) => void) | undefined;
      postMessage(message: { type: string; id: number }) {
        // The page's geodesy module and the CRSs registered by earlier tests, sent before the next work: no answer
        if (message.type === 'geodesy' || message.type === 'crs') return;
        sent.push(message);

        const answer = { image: { width: 256, height: 256 } };

        queueMicrotask(() => this.onmessage?.({ data: { id: message.id, ...answer } }));
      }
      terminate() {}
    }

    const restoreWorkers = setGlobals({ Worker: RecordingWorker, OffscreenCanvas: class {} });
    const signal = new AbortController().signal;

    try {
      const { map, engine } = await create({ workers: 2 });

      map.addRaster({ url: 'https://trek.example/{z}/{y}/{x}.jpg', grid: 'equirectangular', maxZoom: 8 });

      const raster = engine.last('addRaster')?.[6] as (...a: unknown[]) => Promise<unknown>;

      expect(await raster(3, 1, 1, signal)).toEqual({ width: 256, height: 256 });

      // Planned here (level 4 around 74° N, as in the old strips: z - 1 and two levels finer there), drawn by a worker
      // from the source tiles under the Mercator tile
      const { job } = sent.at(-1) as unknown as { job: { size: number; sources: { url: string }[] } };

      expect(sent.at(-1)).toMatchObject({ type: 'reproject', job: { size: 256, n: 16 } });

      const rows = [0, 1, 2].flatMap((row) => [4, 5, 6, 7].map((col) => `https://trek.example/4/${row}/${col}.jpg`));

      expect(job.sources.map((s) => s.url)).toEqual(rows);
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

  test("the relief's credits are the engine's: those of the last relief it read", async () => {
    const { map } = await create({ body: 'moon', terrain: true });

    expect(map.attributions()).toEqual([TERRAIN_CREDITS]);
    map.setTerrain(false);
    expect(map.attributions()).toEqual([]);
  });

  test('setMinZoom and setMaxZoom keep the other end', async () => {
    const { engine, map } = await create({ minZoom: 2, maxZoom: 18 });

    map.setMinZoom(4);
    expect(engine.last('setZoomRange')).toEqual([4, 18]);
    map.setMaxZoom(10);
    expect(engine.last('setZoomRange')).toEqual([4, 10]);
  });
});
