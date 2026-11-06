/** Videos thrown onto the scene: their camera given to the engine as numbers, their frames as they come */
import { describe, expect, test } from 'bun:test';
import { mapHarness } from '../map-harness.ts';

const { create } = await mapHarness();

/** A video element of the page: its size, its listeners, a frame callback run by hand */
const fakeVideo = () => {
  const listeners = new Map<string, () => void>();
  const callbacks: (() => void)[] = [];
  const video = {
    videoWidth: 0,
    videoHeight: 0,
    readyState: 0,
    paused: false,
    addEventListener: (type: string, listener: () => void) => listeners.set(type, listener),
    removeEventListener: (type: string) => listeners.delete(type),
    requestVideoFrameCallback: (callback: () => void) => callbacks.push(callback),
    pause: () => {},
  };

  return { video, listeners, callbacks };
};

describe('videos in the scene', () => {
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
});
