import { afterEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { getCrs, gridNorth } from '../../src/geodesy/geodesy.api.ts';
import { loadPanoramas, type PanoramaHost, photoCamera } from '../../src/imagery/panoramas.ts';
import { panoramaxPanoramas, panoramaxSequence } from '../../src/imagery/panoramax.ts';
import type { FirstPersonView, LonLat } from '../../src/types.ts';

const original = { fetch: globalThis.fetch, createImageBitmap: globalThis.createImageBitmap };

afterEach(() => {
  globalThis.fetch = original.fetch;
  globalThis.createImageBitmap = original.createImageBitmap;
});

/** A map's side of the panoramas: what they set, the ground at 30 m */
const host = () => {
  const set: unknown[][] = [];
  const images: number[] = [];
  const h: PanoramaHost = {
    setPanorama: (...args) => {
      set.push(args);
    },
    setPanoramaImage: (index) => {
      images.push(index);
    },
    clearPanorama: () => {},
    geoidHeight: () => 0,
    firstPerson: () => undefined,
    setFirstPerson: () => {},
    elevationAt: () => 30,
    whenIdle: () => Promise.resolve(),
    listen: () => () => {},
  };

  return { h, set, images };
};

const round = (values: ArrayLike<number>) => Array.from(values, (v) => Math.round(v * 1000) / 1000 + 0);

describe('360° photos as panoramas', () => {
  test("a 360° photo's camera: its middle at its heading, its top up, no focal", () => {
    const east = photoCamera(90);

    expect(east.length).toBe(25);
    // Rows: right (south), down, ahead (east)
    expect(round(east.slice(0, 9))).toEqual([0, -1, 0, 0, 0, -1, 1, 0, 0]);
    // No focal: the engine's sign of an equirectangular image
    expect(east[12]).toBe(0);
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
    expect(round(set[0]?.[4] as Float64Array)).toEqual(round(photoCamera(90)));
    expect(images).toEqual([0]);
  });

  test('removed: the panorama shown hidden, the eye back above the map if it walked in, forgotten by the map', async () => {
    const { h } = host();
    const cleared: string[] = [];
    const forgotten: string[] = [];

    globalThis.fetch = (async () => new Response(new Blob([new Uint8Array(4)]))) as unknown as typeof fetch;
    globalThis.createImageBitmap = (async () => ({ close: () => {} })) as unknown as typeof createImageBitmap;

    const panoramas = await loadPanoramas(
      { ...h, clearPanorama: () => cleared.push('clear'), setFirstPerson: (v) => cleared.push(v ? 'eye' : 'above') },
      { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] },
    );

    panoramas.whenRemoved.push(() => forgotten.push('set'));
    await panoramas.enter({ index: 0 });
    panoramas.remove();
    expect(panoramas.current).toBeUndefined();
    expect(cleared.at(-1)).toBe('above');
    expect(cleared).toContain('clear');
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

    const panoramas = await loadPanoramas(
      {
        ...h,
        elevationAt: () => ground,
        firstPerson: () => (eye ? { height: 1.7, pitch: 90, fov: 75, ...eye } : undefined),
        setFirstPerson: (view) => {
          eye = view;
        },
        whenIdle: () => new Promise<void>((resolve) => (idle = resolve)),
      },
      { photos: [{ url: 'a.jpg', lonLat: [2.33, 48.87] }] },
    );

    await panoramas.enter({ index: 0 });
    expect(eye?.height).toBe(2.5);
    // Finer relief tiles: the ground 1 m lower there
    ground = 29;
    idle();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(eye?.height).toBe(3.5);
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
      expect(pano?.heading).toBeCloseTo(recorded.heading + recorded.gridNorth, 9);

      const [, , , rotation, cameras] = set[i] ?? [];

      expect([...(rotation as Float64Array)]).toEqual(recorded.shown.rotation);
      expect([...(cameras as Float64Array)]).toEqual(recorded.shown.cameras);
    }

    fixture.photoCameras.forEach(({ heading, numbers }: { heading: number; numbers: number[] }) => {
      photoCamera(heading).forEach((n, k) => {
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

    const pictures = await panoramaxSequence('s', 'https://p/api');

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
