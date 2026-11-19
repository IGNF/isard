/** Videos thrown onto the scene: their camera given to the engine as numbers, their frames as they come */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../shared/map-harness.ts';

const { create, canvasOf, restoreContext } = await mapHarness();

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
  test("from its KLV metadata: each frame's camera, above sea level, at the video's time", async () => {
    const { map, engine } = await create();
    const { video, callbacks } = fakeVideo();
    const klv = [0, 10].map((time, i) => ({
      time,
      platform: { heading: 90 },
      sensor: { position: [6 + i * 0.01, 45] as [number, number], altitude: 1000, horizontalFov: 20, verticalFov: 10 },
    }));

    map.addVideo({ video: video as unknown as HTMLVideoElement, klv });

    const [numbers] = engine.last('addProjector') ?? [];

    if (!(numbers instanceof Float64Array)) throw new Error('no projector');
    // The first packet's camera: 1000 m above sea level, looking east level
    expect(Array.from(numbers).slice(0, 3)).toEqual([6, 45, 1000]);
    expect(numbers[4]).toBeCloseTo(90);
    expect(numbers[7]).toBeCloseTo(20);
    expect(numbers[8]).toBeCloseTo(10);
    expect(numbers[9]).toBe(1);

    // Halfway through, a frame: the camera between the two
    video.readyState = 2;
    video.currentTime = 5;
    callbacks.shift()?.();

    const [, moved] = engine.last('setProjector') ?? [];

    expect(moved instanceof Float64Array && moved[0]).toBeCloseTo(6.005);
  });

  test('the camera as numbers, its angle up from the video once its size is known; frames as they come', async () => {
    const { map, engine } = await create();
    const { video, listeners, callbacks } = fakeVideo();
    const shown = map.addVideo({
      video: video as unknown as HTMLVideoElement,
      camera: { position: [2.35, 48.85], direction: 100, tilt: 5, fov: 90 },
      opacity: 0.8,
    });
    const [numbers, opacity] = engine.last('addProjector') ?? [];

    if (!(numbers instanceof Float64Array)) throw new Error('no projector');
    // Before its size, 16:9; then its own
    expect(Array.from(numbers).slice(0, 8)).toEqual([2.35, 48.85, 10, 500, 100, 5, 0, 90]);
    expect(numbers[8]).toBeCloseTo((2 * Math.atan(9 / 16) * 180) / Math.PI);
    expect(opacity).toBeCloseTo(0.8);
    video.videoWidth = 400;
    video.videoHeight = 400;
    listeners.get('loadedmetadata')?.();
    const [, moved] = engine.last('setProjector') ?? [];

    expect(moved instanceof Float64Array && moved[8]).toBeCloseTo(90);

    // A frame copied once the video has one, at each of its frames
    const copies = () => engine.args('setProjectorImage').length;
    const before = copies();

    video.readyState = 2;
    callbacks.shift()?.();
    expect(copies()).toBe(before + 1);
    expect(callbacks.length).toBe(1);
    shown.remove();
    expect(engine.args('removeProjector')).toHaveLength(1);
    callbacks.shift()?.();
    expect(copies()).toBe(before + 1);
  });

  test('a quad: its corners as numbers, its frames copied to it; moved to a camera and back', async () => {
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
    const [numbers, opacity] = engine.last('addQuad') ?? [];

    expect(numbers instanceof Float64Array && Array.from(numbers)).toEqual([
      2.35, 48.86, 10, 2.36, 48.86, 10, 2.36, 48.85, 0, 2.35, 48.85, 0,
    ]);
    expect(opacity).toBe(1);
    video.readyState = 2;
    callbacks.shift()?.();
    expect(engine.args('setQuadImage').length).toBeGreaterThan(0);
    expect(engine.args('addProjector')).toHaveLength(0);

    // From a camera: the quad removed, a projector made
    shown.setCamera({ position: [2.35, 48.85] });
    expect(engine.args('removeQuad')).toHaveLength(1);
    expect(engine.args('addProjector')).toHaveLength(1);
    shown.setCorners([
      [2.35, 48.86],
      [2.36, 48.86],
      [2.36, 48.85],
      [2.35, 48.85],
    ]);
    expect(engine.args('removeProjector')).toHaveLength(1);
    expect(engine.args('addQuad')).toHaveLength(2);
    shown.setOpacity(0.5);
    expect(engine.last('setQuad')?.[2]).toBe(0.5);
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
      const photo = await map.addProjectedImage({
        image: 'https://example.org/front.jpg',
        camera: { position: [2.35, 48.85], fov: 60 },
      });
      const [numbers] = engine.last('addProjector') ?? [];
      const [, image] = engine.last('setProjectorImage') ?? [];

      // The first read closed, the photo at 8192 × 6144; its angle up from its shape
      expect(made.map(({ width, height, closed }) => [width, height, closed])).toEqual([
        [12000, 9000, true],
        [8192, 6144, false],
      ]);
      expect(image).toBe(made[1]);
      expect(numbers instanceof Float64Array && numbers[8]).toBeCloseTo(
        (2 * Math.atan(Math.tan(Math.PI / 6) * 0.75) * 180) / Math.PI,
      );
      photo.setOpacity(0.5);
      expect(engine.last('setProjector')?.[2]).toBe(0.5);
      photo.remove();
      expect(engine.args('removeProjector')).toHaveLength(1);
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
    canvasOf(map).dispatch('webglcontextlost');
    // A frame while it is lost: nothing asked of the freed engine (it would throw)
    callbacks.shift()?.();
    await restoreContext(map);

    const next = map.engine as unknown as typeof engine;

    expect(next).not.toBe(engine);
    expect(next.args('addProjector')).toHaveLength(1);
    callbacks.at(-1)?.();
    expect(next.args('setProjectorImage').length).toBeGreaterThan(0);
    // Destroyed while lost: nothing thrown
    canvasOf(map).dispatch('webglcontextlost');
    map.destroy();
  });
});
