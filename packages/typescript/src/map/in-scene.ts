/** What the videos and the photos in the scene share (`imagery/video.ts`, `imagery/projected-image.ts`): what the map gives
 * them and asks of them, and the engine's calls for a thing thrown from a camera (a projector) or laid on a quad. */

import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A video or a photo in the scene, given again to a new engine */
export interface InScene {
  /** @internal */
  attach(engine: Engine): void;
  /** @internal Its engine lost (freed by the map): let go of without calling it, attached again to the next */
  drop(): void;
  remove(): void;
}

/** What a video or a photo needs of its map */
export interface SceneHost {
  requestRender(): void;
  /** The relief's altitude at a position (where its tiles are loaded): what a drone's camera looks at */
  elevationAt(lonLat: LonLat): number | undefined;
  /** Forgets a removed video or photo */
  forget(item: InScene): void;
}

/** @internal The engine's calls for a projector or a quad, picked once: its place as JSON (a `ProjectorCamera`, `null`
 * for none yet, or `QuadCorners`: `add`, `set`), its image, its removal */
export interface SceneTarget {
  readonly engine: Engine;
  readonly quad: boolean;
  add(place: string, opacity: number): number;
  set(id: number, place: string, opacity: number): void;
  image(id: number, image: HTMLVideoElement | ImageBitmap): void;
  remove(id: number): void;
}

/** Whether a device copies a video's frame itself, probed once per device: Firefox's WebGPU takes images, bitmaps and
 * canvases only (`copyExternalImageToTexture` throws a `TypeError` for a video, which the engine cannot catch) */
const takesVideo = new WeakMap<GPUDevice, boolean>();

/** Whether `device` copies from `video` (a frame there): a copy of one pixel tried */
const copiesVideo = (device: GPUDevice, video: HTMLVideoElement): boolean => {
  const known = takesVideo.get(device);

  if (known !== undefined) return known;

  const texture = device.createTexture({
    size: [1, 1],
    format: 'rgba8unorm',
    // COPY_DST | RENDER_ATTACHMENT (the constants not in the package's types)
    usage: 0x02 | 0x10,
  });
  const refused = (() => {
    try {
      device.queue.copyExternalImageToTexture({ source: video }, { texture }, [1, 1]);
      return false;
    } catch (error) {
      return error instanceof TypeError;
    }
  })();

  texture.destroy();
  takesVideo.set(device, !refused);

  return !refused;
};

/** The canvas each video's frames are drawn into, where the device copies no video */
const frames = new WeakMap<HTMLVideoElement, HTMLCanvasElement>();

/** `video`'s current frame drawn into its canvas, at its size */
const frameOf = (video: HTMLVideoElement): HTMLCanvasElement => {
  const canvas = frames.get(video) ?? document.createElement('canvas');

  frames.set(video, canvas);
  if (canvas.width !== video.videoWidth || canvas.height !== video.videoHeight) {
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
  }
  canvas.getContext('2d')?.drawImage(video, 0, 0);

  return canvas;
};

/** Whether the image is a video (no `HTMLVideoElement` outside a page) */
const isVideo = (image: HTMLVideoElement | ImageBitmap): image is HTMLVideoElement => 'videoWidth' in image;

/** The image as the engine can copy it: a video's frame through a canvas where its device copies no video */
const copyable = (
  engine: Engine,
  image: HTMLVideoElement | ImageBitmap,
): HTMLVideoElement | HTMLCanvasElement | ImageBitmap => {
  const device = isVideo(image) ? engine.gpuDevice() : undefined;

  return device && isVideo(image) && !copiesVideo(device, image) ? frameOf(image) : image;
};

/** @internal The engine's calls for a projector (`addProjector`) or, `quad`, a quad (`addQuad`) */
export const sceneTarget = (engine: Engine, quad: boolean): SceneTarget =>
  quad
    ? {
        engine,
        quad,
        add: (place, opacity) => engine.addQuad(place, opacity),
        set: (id, place, opacity) => engine.setQuad(id, place, opacity),
        image: (id, image) => engine.setQuadImage(id, copyable(engine, image)),
        remove: (id) => engine.removeQuad(id),
      }
    : {
        engine,
        quad,
        add: (place, opacity) => engine.addProjector(place, opacity),
        set: (id, place, opacity) => engine.setProjector(id, place, opacity),
        image: (id, image) => engine.setProjectorImage(id, copyable(engine, image)),
        remove: (id) => engine.removeProjector(id),
      };
