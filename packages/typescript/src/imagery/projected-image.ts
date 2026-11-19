/** A photo thrown onto the scene from the camera that took it (`GeoMap.addProjectedImage`): read once into an image
 * bitmap (at most `LARGEST` pixels a side, as the GPU takes it), its camera given to the engine as numbers, both set
 * again in a new engine. */

import { type InScene, type SceneHost, type SceneTarget, sceneTarget } from '../map/in-scene.ts';
import { request } from '../util/fetch.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { cameraNumbers, type ProjectorCamera } from './video.ts';

export interface ProjectedImageOptions {
  /** The photo: a URL (from another origin, it must allow it: CORS), an image of the page, a file or an image bitmap */
  image: string | HTMLImageElement | Blob | ImageBitmap;
  /** The camera that took it: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden where it does
   * not see */
  camera: ProjectorCamera;
  /** 0 to 1 (default 1) */
  opacity?: number;
}

/** Pixels of the photo's longer side at most: the textures every WebGPU device takes */
const LARGEST = 8192;

/** A photo thrown onto the scene: its camera and opacity */
export class ProjectedImage implements InScene {
  /** The photo as read, at most `LARGEST` pixels a side */
  readonly bitmap: ImageBitmap;
  private camera: ProjectorCamera;
  private opacity: number;
  private id = -1;
  /** The engine's calls for it, a projector's; none while it has no engine */
  private target: SceneTarget | undefined;
  private readonly host: SceneHost;

  /** @internal */
  constructor(host: SceneHost, bitmap: ImageBitmap, { camera, opacity = 1 }: ProjectedImageOptions) {
    this.host = host;
    this.bitmap = bitmap;
    this.camera = camera;
    this.opacity = opacity;
  }

  /** Moves the camera, or turns it */
  setCamera(camera: ProjectorCamera): void {
    this.camera = camera;
    this.send();
  }

  /** 0 to 1 */
  setOpacity(opacity: number): void {
    this.opacity = opacity;
    this.send();
  }

  /** Takes the photo off the map */
  remove(): void {
    this.detach();
    this.bitmap.close();
    this.host.forget(this);
  }

  /** @internal Given to `engine`, a new one (the GPU lost and given back) or the first: the photo copied to it */
  attach(engine: Engine): void {
    this.detach();

    const target = sceneTarget(engine, false);

    this.target = target;
    this.id = target.add(this.numbers(), this.opacity);
    target.image(this.id, this.bitmap);
  }

  /** @internal */
  drop(): void {
    this.target = undefined;
    this.id = -1;
  }

  private detach(): void {
    if (this.target && this.id >= 0) this.target.remove(this.id);
    this.drop();
  }

  private send(): void {
    if (!this.target || this.id < 0) return;
    this.target.set(this.id, this.numbers(), this.opacity);
    this.host.requestRender();
  }

  private numbers(): Float64Array {
    return cameraNumbers(this.camera, this.bitmap.width, this.bitmap.height);
  }
}

/** The photo of `image` read into an image bitmap, its orientation (EXIF) applied, shrunk to `LARGEST` pixels a side */
export const readPhoto = async (image: ProjectedImageOptions['image']): Promise<ImageBitmap> => {
  const source = typeof image === 'string' ? await fetched(image) : image;

  if (isImage(source) && !source.complete) await source.decode();

  const read = await createImageBitmap(source, { imageOrientation: 'from-image', premultiplyAlpha: 'none' });
  const scale = LARGEST / Math.max(read.width, read.height);

  if (scale >= 1) return read;

  const shrunk = await createImageBitmap(read, {
    resizeWidth: Math.round(read.width * scale),
    resizeHeight: Math.round(read.height * scale),
    resizeQuality: 'high',
    premultiplyAlpha: 'none',
  });

  read.close();

  return shrunk;
};

/** An image element (the page's, where there is one) */
const isImage = (source: unknown): source is HTMLImageElement =>
  typeof HTMLImageElement !== 'undefined' && source instanceof HTMLImageElement;

const fetched = async (url: string): Promise<Blob> => {
  const response = await request(url);

  if (!response.ok) throw new Error(`isard: the photo ${url} could not be read (${response.status})`);

  return response.blob();
};
