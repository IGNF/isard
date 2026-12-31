/** Videos and photos in the scene: each one layer of the engine, its place given as JSON, its frames as they come */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create, fetchMock, loseDevice, restoreDevice } = await mapHarness();

/** A video element of the page: its size, its listeners, a frame callback run by hand */
const fakeVideo = () => {
  const listeners = new Map<string, () => void>();
  const callbacks: (() => void)[] = [];
  const video = {
    videoWidth: 0,
    videoHeight: 0,
    readyState: 0,
    currentTime: 0,
    paused: false,
    addEventListener: (type: string, listener: () => void) => listeners.set(type, listener),
    removeEventListener: (type: string) => listeners.delete(type),
    requestVideoFrameCallback: (callback: () => void) => callbacks.push(callback),
    pause: () => {},
  };

  return { video, listeners, callbacks };
};

describe('videos in the scene', () => {
  test('a map destroyed no longer follows its videos', async () => {
    const { map } = await create();
    const { video, listeners, callbacks } = fakeVideo();
    const shown = map.addVideo({ video: video as unknown as HTMLVideoElement });

    expect(callbacks).toHaveLength(1);
    map.destroy();
    // The video's next frame asks for no other: nothing holds the layer, nor the map
    callbacks[0]?.();
    expect(callbacks).toHaveLength(1);
    expect(listeners.size).toBe(0);
    expect(shown.removed).toBe(true);
  });

  test('metadata given while its URL is read: the URL brings nothing more, nor its failure', async () => {
    const { map, engine } = await create();
    const { video } = fakeVideo();
    const told: unknown[] = [];
    const klv = new Uint8Array([1]);

    map.on('error', (event) => told.push(event));
    for (const status of [200, 404]) {
      fetchMock.mockImplementationOnce(async () => new Response(new Uint8Array([2]), { status }));

      const shown = map.addVideo({ video: video as unknown as HTMLVideoElement, klv: 'https://t.test/a.klv' });

      shown.setKlvBytes(klv);
      await new Promise((resolve) => setTimeout(resolve, 5));
      expect(engine.last('setSceneImageKlv')?.[1]).toBe(klv);
    }
    expect(told).toEqual([]);
  });

  test("from its KLV metadata: its bytes read by the engine, which takes each frame's camera from them at the video's time", async () => {
    const { map, engine } = await create();
    const { video, callbacks } = fakeVideo();
    const klv = new Uint8Array([0x06, 0x0e, 0x2b, 0x34]);
    const shown = map.addVideo({ video: video as unknown as HTMLVideoElement, klv });

    // No camera of its own: the packets' (isard-layers' `klv::parse` and `klv::camera_at`, tested there)
    expect(engine.args('addSceneImage')).toHaveLength(1);
    expect(engine.args('setSceneImagePlace')).toHaveLength(0);
    expect(engine.last('setSceneImageKlv')?.[1]).toBe(klv);

    // The packets as the engine read them
    const packets = [{ time: 0, platform: { heading: 90 }, sensor: { altitude: 1000 } }];

    expect(shown.getPackets()).toBeUndefined();
    engine.packets = JSON.stringify(packets);
    expect(shown.getPackets()).toEqual(packets);

    // Halfway through, a frame: the video's time given
    video.readyState = 2;
    video.currentTime = 5;
    callbacks.shift()?.();
    expect(engine.last('setSceneImageTime')?.[1]).toBe(5);
    expect(engine.args('setSceneImageFrame').length).toBeGreaterThan(0);
  });

  test('the camera as the page gave it (its angle up from the image copied: the engine); frames as they come', async () => {
    const { map, engine } = await create();
    const { video, callbacks } = fakeVideo();
    const shown = map.addVideo({
      video: video as unknown as HTMLVideoElement,
      camera: { position: [2.35, 48.85], direction: 100, tilt: 5, fov: 90 },
      opacity: 0.8,
    });
    const [, place] = engine.last('setSceneImagePlace') ?? [];

    expect(JSON.parse(String(place))).toEqual({
      camera: { position: [2.35, 48.85], direction: 100, tilt: 5, fov: 90 },
    });
    expect(engine.last('setSceneImageOpacity')?.[1]).toBeCloseTo(0.8);
    shown.setCamera({ position: [2.35, 48.85], fov: 40 });
    expect(JSON.parse(String(engine.last('setSceneImagePlace')?.[1]))).toEqual({
      camera: { position: [2.35, 48.85], fov: 40 },
    });

    // A frame copied once the video has one, at each of its frames
    const copies = () => engine.args('setSceneImageFrame').length;
    const before = copies();

    video.readyState = 2;
    callbacks.shift()?.();
    expect(copies()).toBe(before + 1);
    expect(callbacks.length).toBe(1);
    const id = shown.id;

    shown.remove();
    expect(engine.args('removeLayer')).toEqual([[id]]);
    callbacks.shift()?.();
    expect(copies()).toBe(before + 1);
  });

  test('a quad: its corners given, its frames copied to it; moved to a camera and back', async () => {
    const { map, engine } = await create();
    const { video, callbacks } = fakeVideo();
    const shown = map.addVideo({
      video: video as unknown as HTMLVideoElement,
      corners: [
        [2.35, 48.86, 10],
        [2.36, 48.86, 10],
        [2.36, 48.85],
        [2.35, 48.85],
      ],
    });
    const [, place] = engine.last('setSceneImagePlace') ?? [];

    expect(JSON.parse(String(place))).toEqual({
      corners: [
        [2.35, 48.86, 10],
        [2.36, 48.86, 10],
        [2.36, 48.85],
        [2.35, 48.85],
      ],
    });
    expect(engine.last('setSceneImageOpacity')?.[1]).toBe(1);
    video.readyState = 2;
    callbacks.shift()?.();

    const copies = () => engine.args('setSceneImageFrame').length;
    const before = copies();

    expect(before).toBeGreaterThan(0);

    // From a camera: the same layer moved, its corners let go of, its frame copied again
    shown.setCamera({ position: [2.35, 48.85] });
    expect(JSON.parse(String(engine.last('setSceneImagePlace')?.[1]))).toEqual({ camera: { position: [2.35, 48.85] } });
    expect(shown.getCorners()).toBeUndefined();
    expect(copies()).toBe(before + 1);
    shown.setCorners([
      [2.35, 48.86],
      [2.36, 48.86],
      [2.36, 48.85],
      [2.35, 48.85],
    ]);
    expect(shown.getCamera()).toBeUndefined();
    expect(engine.args('addSceneImage')).toHaveLength(1);
    expect(engine.args('removeLayer')).toHaveLength(0);
    shown.setOpacity(0.5);
    expect(engine.last('setSceneImageOpacity')?.[1]).toBe(0.5);
  });

  test('a photo: read, shrunk to 8192 pixels a side, thrown from its camera', async () => {
    const { map, engine } = await create();
    const made: { width: number; height: number; closed: boolean }[] = [];
    const bitmap = (width: number, height: number) => {
      const b = { width, height, closed: false, close: () => (b.closed = true) };

      made.push(b);

      return b;
    };
    const was = { fetch: globalThis.fetch, createImageBitmap: globalThis.createImageBitmap };

    Object.assign(globalThis, {
      fetch: async () => new Response(new Blob([new Uint8Array(4)])),
      // A photo of 12000 × 9000 pixels, then shrunk as asked
      createImageBitmap: async (_: unknown, options?: ImageBitmapOptions) =>
        bitmap(options?.resizeWidth ?? 12000, options?.resizeHeight ?? 9000),
    });
    try {
      const photo = map.addProjectedImage({
        image: 'https://example.org/front.jpg',
        camera: { position: [2.35, 48.85], fov: 60 },
      });

      // Copied once read
      expect(engine.args('setSceneImageFrame')).toHaveLength(0);
      await new Promise((resolve) => setTimeout(resolve, 0));

      const [, place] = engine.last('setSceneImagePlace') ?? [];
      const [, image] = engine.last('setSceneImageFrame') ?? [];

      // The first read closed, the photo at 8192 × 6144 (its angle up from its shape: the engine, once copied)
      expect(made.map(({ width, height, closed }) => [width, height, closed])).toEqual([
        [12000, 9000, true],
        [8192, 6144, false],
      ]);
      expect(image).toBe(made[1]);
      expect(JSON.parse(String(place))).toEqual({ camera: { position: [2.35, 48.85], fov: 60 } });
      photo.setOpacity(0.5);
      expect(engine.last('setSceneImageOpacity')?.[1]).toBe(0.5);
      photo.remove();
      expect(engine.args('removeLayer')).toHaveLength(1);
      expect(made[1]?.closed).toBe(true);
    } finally {
      Object.assign(globalThis, was);
    }
  });

  test('the GPU lost: the engine let go of, the video attached to the next one, its frames copied there', async () => {
    const { map, engine } = await create();
    const { video, callbacks } = fakeVideo();

    map.addVideo({ video: video as unknown as HTMLVideoElement, camera: { position: [2.35, 48.85] } });
    video.readyState = 2;
    await loseDevice(map);
    // A frame while it is lost: nothing asked of the freed engine (it would throw)
    callbacks.shift()?.();
    await restoreDevice();

    const next = map.engine as unknown as typeof engine;

    expect(next).not.toBe(engine);
    expect(next.args('addSceneImage')).toHaveLength(1);
    callbacks.at(-1)?.();
    expect(next.args('setSceneImageFrame').length).toBeGreaterThan(0);
    // Destroyed while lost: nothing thrown
    await loseDevice(map);
    map.destroy();
  });
});
