/** The map's options as the engine gets them: defaults, quality, terrain, bodies, basemaps and their credits, zoom range */
import { describe, expect, spyOn, test } from 'bun:test';
import type { ControlSpec } from 'isard/ui';
import type { AtmosphereOptions, ClipVolume } from '../../src/types.ts';
import { creditsOf, FakeElement, FakeEngine, TERRAIN_CREDITS } from '../shared/fakes.ts';
import { mapHarness } from '../shared/map-harness.ts';

const { GeoMap, create, canvasOf, frames, maps, loseDevice, restoreDevice, reported } = await mapHarness();
const { memoryBudget, reportingFirstFailure } = await import('../../src/settings.ts');
const { errorAskingAgain } = await import('../../src/util/fetch.ts');
const { geoplateformeWms, geoplateformeWmts } = await import('../../src/cartography/geoplateforme.ts');
const { IGN_ATTRIBUTION, OPENFREEMAP_ATTRIBUTION } = await import('../../src/cartography/basemaps.ts');

/** The IGN's credits as the map shows them, their links' text */
const IGN_CREDITS = IGN_ATTRIBUTION.replace(/<[^>]*>/g, '');

describe('options', () => {
  test('GPU timing: none on a device without timestamp-query; its flat timings read as parts, the layers as handles', async () => {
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
    expect(engine.calls[0]).toEqual(['setBody', [undefined]]);
    expect(engine.last('setZoomRange')).toEqual([0, 22]);
    expect(engine.last('setMaxPitch')).toEqual([70]);
    expect(engine.last('setProjection')?.[0]).toBe(true);
    expect(engine.last('setSky')).toEqual([true]);
    expect(engine.last('setAtmosphere')).toEqual([undefined]);
    expect(engine.last('setTerrain')).toEqual([undefined, [], []]);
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

  test('quality auto: a slow move drawn with fewer pixels, the still map sharp again before it is idle', async () => {
    const { engine, map } = await create({ quality: 'auto' });
    const start = performance.now() + 1000;
    let idles = 0;

    map.on('idle', () => {
      idles += 1;
    });
    // Twenty frames a second
    for (let i = 0; i < 20; i += 1) {
      map.setCamera({ center: [2 + i / 100, 48] });
      frames.run(start + i * 50);
    }
    expect(engine.last('resize')).toEqual([800, 600, 1]);
    expect([canvasOf(map).width, canvasOf(map).height]).toEqual([800, 600]);
    expect(map.getQuality()).toBe('high');
    // The frame that finds the camera still
    frames.run(start + 1000);
    expect(engine.last('resize')).toEqual([800, 600, 1]);
    expect(idles).toBe(0);
    await Bun.sleep(300);
    expect(engine.last('resize')).toEqual([800, 600, 2]);
    expect([canvasOf(map).width, canvasOf(map).height]).toEqual([1600, 1200]);
    frames.flush();
    expect(idles).toBe(1);
    // The next move starts with the pixels of the last
    [0, 50, 100].forEach((ms, i) => {
      map.setCamera({ center: [3 + i / 100, 48] });
      // The engine asks for it as its camera moves
      map.requestRender();
      frames.run(start + 5000 + ms);
    });
    expect(engine.last('resize')).toEqual([800, 600, 1]);
    map.destroy();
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
    expect(engine.last('setProjection')?.[0]).toBe(false);
    expect(engine.last('setSky')).toEqual([false]);
    expect(engine.last('setImmediateLoading')).toEqual([false]);
    expect(engine.last('setBackground')).toEqual([1, 0, 0]);
    expect(engine.last('setTerrain')).toEqual(['{"exaggeration":2}', [], []]);
    expect(map.getCamera()).toMatchObject({ center: [5, 45], zoom: 8 });
  });

  test('terrain: the options sent as JSON, the exaggeration with them; setTerrain(false) removes it', async () => {
    const { engine, map } = await create({ terrain: true });

    // Every default: the engine resolves the preset
    expect(engine.last('setTerrain')).toEqual(['true', [], []]);
    map.setTerrain('ign');
    expect(engine.last('setTerrain')).toEqual(['"ign"', [], []]);
    map.setTerrain({ model: 'ign', exaggeration: 1.5, geoid: false });
    expect(engine.last('setTerrain')).toEqual(['{"model":"ign","exaggeration":1.5,"geoid":false}', [], []]);
    map.setTerrain({ url: 'https://dem.example/{z}/{x}/{y}.png', encoding: 'mapbox' });
    expect(engine.last('setTerrain')).toEqual([
      '{"url":"https://dem.example/{z}/{x}/{y}.png","encoding":"mapbox"}',
      [],
      [],
    ]);
    map.setTerrain(false);
    expect(engine.last('setTerrain')).toEqual([undefined, [], []]);
  });

  test('terrain COGs: their file by its URL, what reads its grid named by index', async () => {
    const { engine, map } = await create({ terrain: { url: 'https://dem.example/dem.tif' } });
    const [options, loaders, fileGrids] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(options as string)).toEqual({ url: 'https://dem.example/dem.tif', format: 'cog', fileGrid: 0 });
    expect(loaders).toEqual([]);
    expect(fileGrids).toEqual([{ open: expect.any(Function) }]);

    // Only the exaggeration changed: the same source for the engine, which keeps its tiles
    map.setTerrain({ url: 'https://dem.example/dem.tif', exaggeration: 2 });

    const [again] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(again as string)).toEqual({ ...JSON.parse(options as string), exaggeration: 2 });
  });

  test('terrain GeoPackages: known by their extension or their format, what reads their grid named by index', async () => {
    const sources = [
      { url: 'https://dem.example/mnt.gpkg' },
      { url: 'https://dem.example/file', format: 'geopackage' as const },
      { url: 'https://dem.example/n45.dt2' },
    ];
    const { engine } = await create({ terrain: { sources } });
    const [options, , fileGrids] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(options as string).sources).toEqual([
      { url: 'https://dem.example/mnt.gpkg', format: 'geopackage', fileGrid: 0 },
      { url: 'https://dem.example/file', format: 'geopackage', fileGrid: 1 },
      { url: 'https://dem.example/n45.dt2' },
    ]);
    expect(fileGrids).toHaveLength(2);
  });

  test('terrain sources: each COG given the index of its grid, the others sent as they are', async () => {
    const sources = [
      { model: 'terrain-tiles' as const },
      { url: 'https://dem.example/a.tif', bounds: [-5, 41, 10, 51] as [number, number, number, number] },
      { height: 20, mode: 'subtract' as const },
      { url: 'https://dem.example/b', format: 'cog' as const },
    ];
    const { engine, map } = await create({ terrain: { sources, exaggeration: 3 } });
    const [options, , fileGrids] = engine.last('setTerrain') ?? [];

    expect(JSON.parse(options as string)).toEqual({
      exaggeration: 3,
      sources: [
        { model: 'terrain-tiles' },
        { url: 'https://dem.example/a.tif', bounds: [-5, 41, 10, 51], format: 'cog', fileGrid: 0 },
        { height: 20, mode: 'subtract' },
        { url: 'https://dem.example/b', format: 'cog', fileGrid: 1 },
      ],
    });
    expect(fileGrids).toHaveLength(2);

    // The credits are the engine's, as it returned them
    expect(map.attributions()).toContain(TERRAIN_CREDITS);
  });

  test('atmosphere: given to the engine as it is; taken off', async () => {
    const atmosphere = { skyColor: '#ff0000', fogGroundBlend: 0.25 };
    const { engine, map } = await create({ atmosphere });

    expect(engine.last('setAtmosphere')).toEqual([atmosphere]);
    map.setAtmosphere(undefined);
    expect(engine.last('setAtmosphere')).toEqual([undefined]);
  });

  /** What a page in plain JavaScript may give for an atmosphere, and the engine refuses */
  const wrongAtmosphere = { skyColor: 5 } as unknown as AtmosphereOptions;

  test('a setting the engine refuses throws and is not kept: an engine made after a device loss has the one before', async () => {
    const { engine, map } = await create({ atmosphere: { skyColor: '#ff0000' } });

    expect(() => map.setAtmosphere(wrongAtmosphere)).toThrow('isard: atmosphere');
    await loseDevice(map);
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh).not.toBe(engine);
    expect(fresh.last('setAtmosphere')).toEqual([{ skyColor: '#ff0000' }]);
  });

  test('what the page does later with the body and the atmosphere it gave changes nothing of the next engine', async () => {
    const body = { radius: 1000 };
    const atmosphere = { skyColor: '#ff0000' };
    const { map } = await create({ body, atmosphere });

    atmosphere.skyColor = '#00ff00';
    map.setAtmosphere(atmosphere);
    body.radius = 1;
    atmosphere.skyColor = '#0000ff';
    await loseDevice(map);
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(fresh.last('setBody')).toEqual([{ radius: 1000 }]);
    expect(fresh.last('setAtmosphere')).toEqual([{ skyColor: '#00ff00' }]);
  });

  test('a wrong atmosphere set while the device is lost is reported, the map restored without it', async () => {
    const { map } = await create({ background: '#ff0000' });

    await loseDevice(map);
    map.setAtmosphere(wrongAtmosphere);
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(reported.map(String)).toEqual(['Error: isard: atmosphere: invalid type']);
    expect(fresh.last('setAtmosphere')).toEqual([undefined]);
    // The settings after it given too, the map drawn again
    expect(fresh.last('setProjection')).toBeDefined();
    expect(fresh.last('setCamera')).toBeDefined();
  });

  test('a wrong clip volume set while the device is lost is reported, the map restored with the rest', async () => {
    const { map } = await create();

    await loseDevice(map);
    // Its handles are over the map already: they go with it
    map.setClipVolume({ handles: true } as unknown as ClipVolume);
    FakeEngine.failNext.add('setClipVolume');
    await restoreDevice();

    const fresh = map.engine as unknown as FakeEngine;

    expect(reported.map(String)).toEqual(['Error: engine: setClipVolume failed']);
    expect(fresh.last('setViewshed')).toBeDefined();
    expect(fresh.last('setSun')).toBeDefined();
    expect(map.getClipVolume()).toBeUndefined();
    // Told once: not given to the engine after
    await loseDevice(map);
    await restoreDevice();
    expect(reported).toHaveLength(1);
  });

  test('a relief the engine refuses, set while the device is lost, is reported, the map restored without it', async () => {
    const { map } = await create();

    await loseDevice(map);
    map.setTerrain(true);
    FakeEngine.failNext.add('setTerrain');
    await restoreDevice();

    expect(reported.map(String)).toEqual(['Error: engine: setTerrain failed']);
    expect((map.engine as unknown as FakeEngine).last('setCamera')).toBeDefined();
    expect(map.attributions()).not.toContain(TERRAIN_CREDITS);
  });

  test('a map refused at its creation leaves nothing in the page: its engine freed, its canvas gone', async () => {
    const container = new FakeElement('div');
    const made = FakeEngine.instances.length;

    await expect(GeoMap.create(container as unknown as HTMLElement, { atmosphere: wrongAtmosphere })).rejects.toThrow(
      'isard: atmosphere',
    );
    FakeEngine.failNext.add('setBody');
    await expect(GeoMap.create(container as unknown as HTMLElement)).rejects.toThrow('setBody');

    // Refused before any engine is asked for
    const unknownControl = { type: 'compass' } as unknown as ControlSpec;

    await expect(
      GeoMap.create(container as unknown as HTMLElement, { controls: [{ type: 'scale' }, unknownControl] }),
    ).rejects.toThrow('no control of type "compass"');

    const engines = FakeEngine.instances.slice(made);

    expect(engines).toHaveLength(2);
    expect(engines.every((engine) => engine.freed)).toBe(true);
    expect(container.children).toHaveLength(0);
  });

  test('a background that is not a color is refused, the one drawn kept', async () => {
    const { engine, map } = await create({ background: '#fff' });

    expect(() => map.setBackground('not a color')).toThrow('isard: background: "not a color" is not a CSS color');
    expect(engine.last('setBackground')).toEqual([1, 1, 1]);
    await expect(create({ background: 'not a color' })).rejects.toThrow('isard: background');
  });

  test('no container: refused before the engine is asked for', async () => {
    const made = FakeEngine.instances.length;

    await expect(GeoMap.create(null as unknown as HTMLElement)).rejects.toThrow('needs the element the map fills');
    expect(FakeEngine.instances.length).toBe(made);
  });

  test('credits follow the basemap, hillshade and relief; a name basemaps no longer have throws, naming the new one', async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, {
      basemap: 'ign-plan',
      workers: false,
      attributionControl: { customAttribution: 'Mine' },
    });

    maps.push(map);

    const engine = map.engine as unknown as FakeEngine;

    expect(creditsOf(container)).toBe(`${IGN_CREDITS} | Mine`);
    map.setBasemap('none');
    expect(creditsOf(container)).toBe('Mine');
    // The relief's credits are those the engine returns
    map.setTerrain(true);
    expect(creditsOf(container)).toBe(`${TERRAIN_CREDITS} | Mine`);
    map.setTerrain(false);
    expect(creditsOf(container)).toBe('Mine');
    // The IGN hillshade: the IGN credits once
    map.setBasemap('none', 0.4);
    expect(creditsOf(container)).toBe(`${IGN_CREDITS} | Mine`);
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

    expect(creditsOf(container)).toBe(TERRAIN_CREDITS);
  });

  test("a raster's credits while it is on the map; the Géoplateforme's rasters credit the IGN", async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, { basemap: 'none', workers: false });

    maps.push(map);

    const cadastre = map.addRaster(geoplateformeWms('CADASTRALPARCELS.PARCELLAIRE_EXPRESS'));

    expect(creditsOf(container)).toBe(IGN_CREDITS);

    const engine = map.engine as unknown as FakeEngine;

    expect(String(engine.last('addRaster')?.[0])).toContain('BBOX={bbox}&WIDTH=256&HEIGHT=256');
    // Under the basemap's credits, which come first
    map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png', attribution: 'Example' });
    map.setBasemap('ign-plan');
    expect(creditsOf(container)).toBe(`${IGN_CREDITS} | Example`);
    map.setBasemap('none');
    cadastre.remove();
    expect(creditsOf(container)).toBe('Example');
    // The same WMTS URL as the IGN's basemaps
    expect(geoplateformeWmts('ORTHOIMAGERY.ORTHOPHOTOS', { format: 'image/jpeg' }).url).toBe(
      'https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&STYLE=normal&TILEMATRIXSET=PM' +
        '&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&FORMAT=image/jpeg',
    );
    // A Web Mercator set with some of its levels (LiDAR HD's): its deepest the layer's
    expect(geoplateformeWmts('IGNF_LIDAR-HD_CLASS', { matrixSet: 'PM_0_18' })).toMatchObject({ maxZoom: 18 });
    expect(geoplateformeWmts('X', { matrixSet: 'PM_6_16' })).toMatchObject({ minZoom: 6, maxZoom: 16 });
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

    // Its size, its halo and its globe's color are the engine's to read
    expect(engine.last('setBody')).toEqual(['moon']);
    expect(engine.args('setGlobeColor')).toEqual([]);
    expect(engine.args('addRaster')).toEqual([]);
    expect(engine.last('setBackground')).toEqual([0, 0, 0]);
    expect(map.getCamera()).toEqual({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 });

    // The credits of the page only
    expect(creditsOf(container)).toBe('NASA');
    // The body's own relief is the engine's to resolve: only `true` is sent
    map.setTerrain(true);
    expect(engine.last('setTerrain')).toEqual(['true', [], []]);
    map.setTerrain({ url: 'https://moon.example/{z}/{x}/{y}.bil', exaggeration: 3 });
    expect(engine.last('setTerrain')).toEqual([
      '{"url":"https://moon.example/{z}/{x}/{y}.bil","exaggeration":3}',
      [],
      [],
    ]);
  });

  test('another body: given to the engine as it is', async () => {
    const body = { radius: 3396190, flattening: 0.00589, atmosphere: true, color: '#c1440e' };
    const { engine } = await create({ body });

    expect(engine.last('setBody')).toEqual([body]);
    expect(engine.args('setGlobeColor')).toEqual([]);
  });

  test("Mars: none of the Earth's defaults", async () => {
    const container = new FakeElement('div');
    const map = await GeoMap.create(container as unknown as HTMLElement, { body: 'mars', workers: false });

    maps.push(map);

    const engine = map.engine as unknown as FakeEngine;

    expect(engine.calls[0]).toEqual(['setBody', ['mars']]);
    expect(engine.args('addRaster')).toEqual([]);
    expect(engine.last('setBackground')).toEqual([0, 0, 0]);
    expect(map.getCamera()).toEqual({ center: [0, 0], zoom: 2, pitch: 0, bearing: 0 });
    map.setTerrain({ exaggeration: 2 });
    expect(engine.last('setTerrain')).toEqual(['{"exaggeration":2}', [], []]);
  });

  test('an equirectangular raster is planned by the engine from its levels, one level finer in Web Mercator', async () => {
    const { engine, map } = await create();

    map.addRaster({ url: 'https://trek.example/{z}/{y}/{x}.jpg', grid: 'equirectangular', maxZoom: 8 });

    const [url, , minZoom, maxZoom, , , size, loader, , grid] = engine.last('addRaster') ?? [];

    expect([url, minZoom, maxZoom, size, loader]).toEqual([
      'https://trek.example/{z}/{y}/{x}.jpg',
      1,
      9,
      undefined,
      undefined,
    ]);
    expect(grid).toMatchObject({ equirectangular: [0, 8] });
    map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });
    // Its zooms the engine's defaults, no grid
    expect(engine.last('addRaster')?.slice(3)).toEqual([undefined, 1, 1, undefined, undefined, true, undefined]);
  });

  test("a raster in another grid is masked by polygons, a vector tiles' layer or another raster, and masks one", async () => {
    const { map, engine } = await create();
    const moon = map.addRaster({ url: 'https://trek.example/{z}/{y}/{x}.jpg', grid: 'equirectangular' });
    const tiles = map.addRaster({ url: 'https://tiles.example/{z}/{x}/{y}.png' });

    moon.setMask({ polygons: [] });
    moon.setMask({ vectorTiles: map.vectorTiles(), layer: 'water' });
    expect(engine.last('setRasterDataMask')?.[0]).toBe(moon.id);
    expect(engine.last('setRasterDataMask')?.[1]).toBeNumber();
    moon.setMask({ raster: tiles });
    expect(engine.last('setRasterDataMask')?.slice(0, 2)).toEqual([moon.id, tiles.id]);
    tiles.setMask({ raster: moon });
    expect(engine.last('setRasterDataMask')?.slice(0, 2)).toEqual([tiles.id, moon.id]);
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

describe("the tiles of files' failures", () => {
  test('the first failure of each file said once on the console, a request given up never; the error still thrown', async () => {
    const warn = spyOn(console, 'warn').mockImplementation(() => undefined);
    const failure = new Error('isard: nitf://https://h/a.ntf/0/1/0/0: no isard_nitf_bg.wasm to read it');
    const read = reportingFirstFailure(async (url: string, _priority: string) => {
      if (url.includes('given-up')) throw new DOMException('isard: aborted', 'AbortError');
      if (url.includes('fine')) return url;
      throw failure;
    });

    expect(await read('pmtiles://https://h/fine.pmtiles/3/4/5', 'auto')).toBe('pmtiles://https://h/fine.pmtiles/3/4/5');
    await expect(read('cog://https://h/given-up.tif/0/0/0', 'auto')).rejects.toThrow('aborted');
    expect(warn).not.toHaveBeenCalled();

    await expect(read('nitf://https://h/a.ntf/0/1/0/0', 'auto')).rejects.toBe(failure);
    await expect(read('nitf://https://h/a.ntf/0/1/1/0', 'low')).rejects.toBe(failure);
    expect(warn.mock.calls).toEqual([
      ['isard: nitf://https://h/a.ntf/0: a tile could not be read (its next failures not reported)', failure],
    ]);

    // Another file: said too
    await expect(read('cog://https://h/b.tif/2/0/0', 'auto')).rejects.toBe(failure);
    expect(warn).toHaveBeenCalledTimes(2);

    // One never asked again, one whose credentials are refused: their layer says them
    for (const askAgain of ['never', 'refused'] as const) {
      const failure = errorAskingAgain(`isard: cog://https://h/${askAgain}.tif/0/0/0: it failed`, askAgain);
      const failing = reportingFirstFailure(async (_url: string) => {
        throw failure;
      });

      await expect(failing(`cog://https://h/${askAgain}.tif/0/0/0`)).rejects.toBe(failure);
    }
    expect(warn).toHaveBeenCalledTimes(2);
    warn.mockRestore();
  });
});

describe("where a map's files are served from", () => {
  test("a map without `assetsUrl` leaves the services' module where another map set it; a minimap takes its map's", async () => {
    const { servicesModuleUrl } = await import('../../src/services/module.ts');
    const { MinimapControl } = await import('isard/ui');
    const { map } = await create({ assetsUrl: 'https://cdn.test/isard/' });

    expect(String(servicesModuleUrl())).toStartWith('https://cdn.test/isard/');
    await create();
    expect(String(servicesModuleUrl())).toStartWith('https://cdn.test/isard/');

    const made = spyOn(GeoMap, 'create').mockImplementation(() => new Promise(() => undefined));

    new MinimapControl().onAdd(map);
    expect(made.mock.calls[0]?.[1]?.assetsUrl).toBe('https://cdn.test/isard/');
    made.mockRestore();
  });

  test("a raster's `loader` with the equirectangular grid is refused: it would never be called", async () => {
    const { map } = await create();
    const loader = async () => new Uint8Array();

    expect(() => map.addRaster({ loader, grid: 'equirectangular', maxZoom: 5 } as never)).toThrow('loader');
  });
});
