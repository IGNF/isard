import { afterEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { getCrs, gridNorth, registerCrs } from '../../src/generated/geodesy/geodesy.ts';
import { panoramaPhotoCamera } from '../../src/generated/imagery/module.ts';
import { type PanoramaOptions, Panoramas } from '../../src/generated/imagery/panoramas.ts';
import { panoramaxPanoramas, panoramaxSequence } from '../../src/generated/imagery/panoramax.ts';
import type { Engine } from '../../src/generated/wasm/isard_webgpu.js';
import type { GeoMap } from '../../src/map.ts';
import type { FirstPersonView, LonLat } from '../../src/types.ts';

const original = { fetch: globalThis.fetch, createImageBitmap: globalThis.createImageBitmap };

afterEach(() => {
  globalThis.fetch = original.fetch;
  globalThis.createImageBitmap = original.createImageBitmap;
});

/** A map's side of the panoramas: its engine, what they set there (each panorama shown without the layer's id), the
 * ground at 30 m */
const host = () => {
  const set: unknown[][] = [];
  const images: number[] = [];
  const engine = {
    addPanoramas: () => 1,
    setLayerVisible: () => {},
    setPanoramaOpacity: () => {},
    setPanorama: (...args: unknown[]) => {
      set.push(args.slice(1));
    },
    setPanoramaImage: (_id: number, index: number) => {
      images.push(index);
    },
    clearPanorama: () => {},
    removeLayer: () => {},
  };
  const h = {
    engine,
    requestRender: () => {},
    detach: () => {},
    track: <T>(work: Promise<T>) => work,
    geoidHeight: () => 0,
    getFirstPerson: (): Readonly<Required<FirstPersonView>> | undefined => undefined,
    setFirstPerson: (_view: FirstPersonView | undefined) => {},
    elevationAt: (_lonLat: LonLat): number | undefined => 30,
    whenIdle: () => Promise.resolve(),
    // Nobody listens to the map's `error`: the console
    failed: (error: Error, _what: object, say: (error: Error) => void): unknown => say(error),
    on: () => () => {},
    getContainer: () => ({ addEventListener: () => {}, removeEventListener: () => {} }),
  };

  return { h, set, images };
};

/** Panoramas added to the map `h` */
const add = (h: ReturnType<typeof host>['h'], options: PanoramaOptions) => {
  const panoramas = new Panoramas(h as unknown as GeoMap, options);

  panoramas.attach(h.engine as unknown as Engine);

  return panoramas;
};

/** Panoramas added to the map `h`, once read */
const loadPanoramas = async (h: ReturnType<typeof host>['h'], options: PanoramaOptions) => {
  const panoramas = add(h, options);

  await panoramas.ready;

  return panoramas;
};

const round = (values: ArrayLike<number>) => Array.from(values, (v) => Math.round(v * 1000) / 1000 + 0);

describe('the files of calibrated panoramas', () => {
  test('a failure names the file that failed', async () => {
    const files = {
      orientationsUrl: 'https://t.test/orientations.json',
      calibrationUrl: 'https://t.test/cameras.json',
    };
    const failing = async (bad: string) => {
      const { h } = host();
      const urls: unknown[] = [];

      h.failed = (_error, what) => urls.push((what as { url?: string }).url);
      globalThis.fetch = (async (url: unknown) =>
        String(url) === bad
          ? new Response('', { status: 404 })
          : new Response('{"type":"FeatureCollection","features":[]}')) as unknown as typeof fetch;
      await expect(add(h, { url: 'https://t.test/{cameraId}/{panoId}.jpg', ...files }).ready).rejects.toThrow('404');

      return urls;
    };

    expect(await failing(files.calibrationUrl)).toEqual([files.calibrationUrl]);
    expect(await failing(files.orientationsUrl)).toEqual([files.orientationsUrl]);
  });
});

describe('360° photos as panoramas', () => {
  test("a 360° photo's camera: its middle at its heading, its top up, no focal", () => {
    const east = panoramaPhotoCamera(90);

    // Rows: right (south), down, ahead (east)
    expect(round(east.rotation)).toEqual([0, -1, 0, 0, 0, -1, 1, 0, 0]);
    // No focal: the engine's sign of an equirectangular image
    expect(east.projection[0]).toBe(0);
  });

  test('loaded in their order, above the ground; shown in their frame east, north, up, their image given', async () => {
    const { h, set, images } = host();

    globalThis.fetch = (async () => new Response(new Blob([new Uint8Array(4)]))) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = await loadPanoramas(h, {
      photos: [
        { url: 'a.jpg', lonLat: [2.33, 48.87], heading: 90, id: 'a' },
        { url: 'b.jpg', lonLat: [2.3302, 48.87], height: 1.5 },
      ],
    });

    expect(panoramas.list.map((p) => [p.id, p.height, p.heading])).toEqual([
      ['a', 32.5, 90],
      [1, 31.5, 0],
    ]);
    await panoramas.show(0);
    expect(round(set[0]?.[3] as Float64Array)).toEqual([1, 0, 0, 0, 1, 0, 0, 0, 1]);
    expect(JSON.parse(set[0]?.[4] as string)).toEqual([panoramaPhotoCamera(90)]);
    expect(images).toEqual([0]);
  });

  test('given to a new engine, the panorama shown is placed again with its image, not downloaded again', async () => {
    const { h, set, images } = host();
    let downloads = 0;

    globalThis.fetch = (async () => {
      downloads += 1;

      return new Response(new Blob([new Uint8Array(4)]));
    }) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = await loadPanoramas(h, { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] });

    await panoramas.show(0);

    const placed = set.length;

    panoramas.attach(h.engine as unknown as Engine);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(downloads).toBe(1);
    expect(set.length).toBe(placed + 1);
    expect(images).toEqual([0, 0]);
  });

  test("removed: the engine's layer gone, the eye back above the map if it walked in, forgotten by the map", async () => {
    const { h } = host();
    const cleared: string[] = [];
    const forgotten: string[] = [];

    globalThis.fetch = (async () => new Response(new Blob([new Uint8Array(4)]))) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = await loadPanoramas(
      {
        ...h,
        engine: { ...h.engine, removeLayer: () => cleared.push('removed') },
        setFirstPerson: (v) => cleared.push(v ? 'eye' : 'above'),
      },
      { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] },
    );

    panoramas.whenRemoved.push(() => forgotten.push('set'));
    await panoramas.enter({ index: 0 });
    panoramas.remove();
    expect(panoramas.current).toBeUndefined();
    expect(cleared.at(-1)).toBe('above');
    expect(cleared).toContain('removed');
    expect(forgotten).toEqual(['set']);
    // Once only
    panoramas.remove();
    expect(forgotten).toEqual(['set']);
  });

  test('walked in before the relief is fine: the eye kept at the cameras once the map has loaded it', async () => {
    const { h } = host();
    let ground = 30;
    let eye: FirstPersonView | undefined;
    let idle = () => {};

    globalThis.fetch = (async () => new Response(new Blob([new Uint8Array(4)]))) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = add(
      {
        ...h,
        elevationAt: () => ground,
        getFirstPerson: () => (eye ? { height: 1.7, pitch: 90, fov: 75, ...eye } : undefined),
        setFirstPerson: (view) => {
          eye = view;
        },
        whenIdle: () => new Promise<void>((resolve) => (idle = resolve)),
      },
      { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] },
    );

    await panoramas.enter({ index: 0 });
    expect(eye?.height).toBe(2.5);
    // Finer relief tiles: the ground 1 m lower there, the photo with it
    ground = 29;
    idle();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(eye?.height).toBe(2.5);
    expect(panoramas.list[0]?.height).toBe(31.5);
  });

  /** A photo shown on a relief that refines: its height is told with each place, its image each time it is given */
  const refined = (downloads: { count: number }, answer: () => Promise<Response>) => {
    const { h, set, images } = host();
    const relief = { ground: 30, idle: () => {} };

    globalThis.fetch = (async (_url: string, init?: RequestInit) => {
      downloads.count += 1;

      const response = await answer();

      init?.signal?.throwIfAborted();

      return response;
    }) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = add(
      {
        ...h,
        elevationAt: () => relief.ground,
        whenIdle: () => new Promise<void>((resolve) => (relief.idle = resolve)),
      },
      { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] },
    );

    return { panoramas, relief, set, images };
  };
  const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

  test('the ground changed under a photo shown: placed again with its image, not downloaded again', async () => {
    const downloads = { count: 0 };
    const { panoramas, relief, set, images } = refined(downloads, async () => new Response('photo'));

    await panoramas.show(0);
    relief.ground = 29;
    relief.idle();
    await settled();
    expect(set.map((args) => args[2])).toEqual([32.5, 31.5]);
    // The engine lets go of a panorama's images with its place: given again
    expect(images).toEqual([0, 0]);
    expect(downloads.count).toBe(1);
  });

  test('the ground changed while its image downloads: the download goes on, shown resolves with the image', async () => {
    const downloads = { count: 0 };
    let arrive = (_: Response) => {};
    const { panoramas, relief, set, images } = refined(
      downloads,
      () => new Promise<Response>((resolve) => (arrive = resolve)),
    );
    const shown = panoramas.show(0);

    await settled();
    relief.ground = 29;
    relief.idle();
    await settled();
    expect(set.map((args) => args[2])).toEqual([32.5, 31.5]);
    arrive(new Response('photo'));
    await shown;
    expect(images).toEqual([0]);
    expect(downloads.count).toBe(1);
  });

  test('removed while its files are read: nobody walks in', async () => {
    const { h } = host();
    const eyes: unknown[] = [];
    const panoramas = add(
      { ...h, setFirstPerson: (view) => eyes.push(view) },
      { photos: [{ url: 'a.jpg', lonLat: [2, 48] }] },
    );
    const entered = panoramas.enter({ index: 0 });

    panoramas.remove();
    await entered;
    expect(eyes.filter(Boolean)).toEqual([]);
  });
});

describe("a vehicle's panoramas, its attitudes in a CRS's grid", () => {
  /** A panorama at a position, the vehicle heading 30° from the grid's north there: the heading of its frame */
  const headed = async (crs: string, lonLat: LonLat) => {
    const { h, set } = host();
    const [x, y] = getCrs(crs).forward(lonLat);
    const orientations = {
      crs: { properties: { name: crs } },
      features: [{ geometry: { coordinates: [x, y, 40] }, properties: { id: 1, heading: 30, pitch: 0, roll: 0 } }],
    };

    globalThis.fetch = (async (url: string) =>
      Response.json(url === 'orientations' ? orientations : [])) as unknown as typeof fetch;

    const panoramas = await loadPanoramas(h, {
      url: '{panoId}.jpg',
      orientationsUrl: 'orientations',
      calibrationUrl: 'c',
    });

    await panoramas.show(0);

    const rotation = set[0]?.[3];
    const [cos = 0, sin = 0] = rotation instanceof Float64Array ? rotation : [];

    return (Math.atan2(sin, cos) * 180) / Math.PI;
  };

  test.each([
    ['Lambert-93 at Brest', 'EPSG:2154', [-4.49, 48.39]],
    ['Lambert-93 at Strasbourg', 'EPSG:2154', [7.75, 48.58]],
    ['CC49 at Strasbourg', 'EPSG:3949', [7.75, 48.58]],
    ['UTM 20 N in Guadeloupe', 'EPSG:5490', [-61.55, 16.25]],
  ] as const)('%s: turned by the grid north there', async (_, crs, lonLat) => {
    const north = gridNorth(crs, [lonLat[0], lonLat[1]]);
    const frame = await headed(crs, [lonLat[0], lonLat[1]]);

    expect(Math.abs(north)).toBeGreaterThan(0.1);
    expect(frame).toBeCloseTo(30 + north, 6);
  });

  test("Lambert-93: the convergence of its cone's formula, sin(46.5°) · (3° - longitude)", async () => {
    const frame = await headed('EPSG:2154', [-4.49, 48.39]);

    expect(frame).toBeCloseTo(30 - Math.sin((46.5 * Math.PI) / 180) * (3 + 4.49), 1);
  });

  test('a panorama at Brest in Lambert-93: its heading from true north, the grid north added (#508)', async () => {
    const { h } = host();
    const [x, y] = getCrs('EPSG:2154').forward([-4.49, 48.39]);

    globalThis.fetch = (async (url: string) =>
      Response.json(
        url === 'orientations'
          ? { features: [{ geometry: { coordinates: [x, y, 40] }, properties: { heading: 30, pitch: 0, roll: 0 } }] }
          : [],
      )) as unknown as typeof fetch;

    const panoramas = await loadPanoramas(h, {
      url: '{panoId}.jpg',
      orientationsUrl: 'orientations',
      calibrationUrl: 'c',
    });

    expect(panoramas.list[0]?.heading).toBeCloseTo(30 + gridNorth('EPSG:2154', [-4.49, 48.39]), 9);
  });

  test('positions in a CRS the page registered by a proj4 definition', async () => {
    const { h } = host();
    // Lambert-93's definition under a name of the page's own
    registerCrs(
      'PAGE:93',
      '+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000 +ellps=GRS80 +units=m +no_defs',
    );
    const [x, y] = getCrs('EPSG:2154').forward([-4.49, 48.39]);

    globalThis.fetch = (async (url: string) =>
      Response.json(
        url === 'orientations'
          ? { features: [{ geometry: { coordinates: [x, y, 40] }, properties: { heading: 30 } }] }
          : [],
      )) as unknown as typeof fetch;

    const panoramas = await loadPanoramas(h, {
      url: '{panoId}.jpg',
      orientationsUrl: 'orientations',
      calibrationUrl: 'c',
      crs: 'PAGE:93',
    });

    expect(panoramas.list[0]?.lonLat[0]).toBeCloseTo(-4.49, 9);
    expect(panoramas.list[0]?.lonLat[1]).toBeCloseTo(48.39, 9);
    expect(panoramas.list[0]?.heading).toBeCloseTo(30 + gridNorth('EPSG:2154', [-4.49, 48.39]), 9);
  });

  test("positions in a CRS the application computes (proj4js's object), through the geodesy module", async () => {
    const { h } = host();
    const lambert93 = getCrs('EPSG:2154');

    // The application's own conversion, Lambert-93's here
    registerCrs('APP:93', {
      forward: (lonLat) => lambert93.forward(lonLat),
      inverse: (xy) => lambert93.inverse(xy),
    });
    const [x, y] = lambert93.forward([-4.49, 48.39]);

    globalThis.fetch = (async (url: string) =>
      Response.json(
        url === 'orientations'
          ? { features: [{ geometry: { coordinates: [x, y, 40] }, properties: { heading: 30 } }] }
          : [],
      )) as unknown as typeof fetch;

    const panoramas = await loadPanoramas(h, {
      url: '{panoId}.jpg',
      orientationsUrl: 'orientations',
      calibrationUrl: 'c',
      crs: 'APP:93',
    });

    expect(panoramas.list[0]?.lonLat[0]).toBeCloseTo(-4.49, 9);
    expect(panoramas.list[0]?.lonLat[1]).toBeCloseTo(48.39, 9);
    // The grid north measured from its conversion, within some 1e-5 degree of the exact one
    expect(panoramas.list[0]?.heading).toBeCloseTo(30 + gridNorth('EPSG:2154', [-4.49, 48.39]), 4);
  });

  test('against tests/fixtures/panoramas.json (read by isard-layers too): frames and cameras as recorded', async () => {
    const fixture = JSON.parse(
      readFileSync(join(import.meta.dir, '../../../../tests/fixtures/panoramas.json'), 'utf8'),
    );
    const { calibrated } = fixture;
    const { h, set } = host();

    h.geoidHeight = () => calibrated.geoidHeight;
    globalThis.fetch = (async (url: string) =>
      Response.json(
        url === 'orientations' ? calibrated.orientations : calibrated.calibrations,
      )) as unknown as typeof fetch;

    const panoramas = await loadPanoramas(h, {
      url: 'images/{panoId}-{cameraId}.jpg',
      orientationsUrl: 'orientations',
      calibrationUrl: 'calibrations',
      backgroundDistance: calibrated.backgroundDistance,
      opacity: calibrated.opacity,
    });

    for (const [i, recorded] of calibrated.panoramas.entries()) {
      const pano = panoramas.list[i];

      await panoramas.show(i).catch(() => undefined);
      expect(pano?.lonLat[0]).toBeCloseTo(recorded.lonLat[0], 9);
      expect(pano?.height).toBeCloseTo(recorded.height, 9);
      // #508: the file's heading, recorded before, plus the grid north there
      // True north's heading of the whole attitude (pitch and roll move it by a few thousandths of a degree): was the
      // grid north added
      expect(pano?.heading).toBeCloseTo(recorded.heading + recorded.gridNorth, 2);

      const [, , , rotation, cameras] = set[i] ?? [];

      (rotation as Float64Array).forEach((n, k) => {
        expect(n).toBeCloseTo(recorded.shown.rotation[k], 9);
      });
      // The cameras as the file gives them (the engine reads them: tests/imagery_panoramas.rs)
      expect(JSON.parse(cameras as string)).toEqual(calibrated.calibrations);
    }

    fixture.photoCameras.forEach(({ heading, numbers }: { heading: number; numbers: number[] }) => {
      panoramaPhotoCamera(heading).rotation.forEach((n, k) => {
        expect(n).toBeCloseTo(numbers[k] ?? Number.NaN, 12);
      });
    });
  });
});

describe('Panoramax sequences', () => {
  /** A STAC item of a photo, 360° or flat */
  const item = (id: string, fov: number) => ({
    id,
    collection: 's',
    geometry: { type: 'Point', coordinates: [2.33, 48.87] },
    properties: { 'view:azimuth': 30, 'pers:interior_orientation': { field_of_view: fov } },
    assets: { sd: { href: `${id}.jpg` }, hd: { href: '' }, thumb: { href: '' } },
  });

  test('its photos page after page, in their order; its 360° photos as panoramas', async () => {
    const asked: string[] = [];

    globalThis.fetch = (async (url: string) => {
      asked.push(url);

      return Response.json(
        url.includes('startAfterRank')
          ? { features: [item('c', 360)], links: [] }
          : {
              features: [item('a', 360), item('b', 95)],
              links: [{ rel: 'next', href: 'https://p/api/collections/s/items?limit=500&startAfterRank=2' }],
            },
      );
    }) as unknown as typeof fetch;

    const pictures = await panoramaxSequence('s', { api: 'https://p/api' });

    expect(pictures.map((p) => p.id)).toEqual(['a', 'b', 'c']);
    expect(asked.length).toBe(2);
    expect(panoramaxPanoramas(pictures)).toEqual([
      { id: 'a', url: 'a.jpg', lonLat: [2.33, 48.87], heading: 30 },
      { id: 'c', url: 'c.jpg', lonLat: [2.33, 48.87], heading: 30 },
    ]);
  });

  test('around a photo of a long sequence: the page holding it, then as many photos before it as after', async () => {
    const asked: string[] = [];
    const page = (ids: string[], prev?: string, next?: string) => ({
      features: ids.map((id) => item(id, 360)),
      links: [...(prev ? [{ rel: 'prev', href: prev }] : []), ...(next ? [{ rel: 'next', href: next }] : [])],
    });

    globalThis.fetch = (async (url: string) => {
      asked.push(url);
      if (url.includes('withPicture=m')) return Response.json(page(['m'], 'https://p/before', 'https://p/after'));

      return Response.json(url.endsWith('before') ? page(['k', 'l']) : page(['n', 'o']));
    }) as unknown as typeof fetch;

    const pictures = await panoramaxSequence('s', { api: 'https://p/api', around: 'm', max: 3 });

    expect(pictures.map((p) => p.id)).toEqual(['l', 'm', 'n']);
    expect(asked[0]).toBe('https://p/api/collections/s/items?limit=500&withPicture=m');
  });
});
