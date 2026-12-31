/** The hand-written part of the photos and videos in the scene (`generated/imagery/projected-image.ts`,
 * `generated/imagery/video.ts`, declared in Rust): a photo read once into an image bitmap (at most `LARGEST` pixels a
 * side, as the GPU takes it), a video's element and its frames copied as they come (through a canvas where the device
 * copies no video: Firefox), a drone video's metadata downloaded, and the converters sending their places and images to
 * the engine, where each is one layer (`addSceneImage`). */

import type { KlvFrame, ProjectorCamera } from '../generated/imagery/module.ts';
import type { ProjectedImageOptions } from '../generated/imagery/projected-image.ts';
import type { VideoOptions } from '../generated/imagery/video.ts';
import type { Engine } from '../generated/wasm/isard_webgpu.js';
import { Layer } from '../layers/layers.ts';
import type { GeoMap } from '../map.ts';
import { fetchOk } from '../util/fetch.ts';
import { checkUrl } from '../util/requests.ts';

/** A corner of a quad in space: where it stands, and metres above the ground under the quad's middle (default 0) */
export type QuadCorner = [lon: number, lat: number, height?: number];

/** The four corners of a quad, from the image's top left, clockwise: a rectangle (a screen, a façade), or a quad in a
 * plane, the image laid on it in perspective */
export type QuadCorners = [topLeft: QuadCorner, topRight: QuadCorner, bottomRight: QuadCorner, bottomLeft: QuadCorner];

/** Pixels of the photo's longer side at most: the textures every WebGPU device takes */
const LARGEST = 8192;

/** `HTMLMediaElement.HAVE_CURRENT_DATA`: a frame to copy */
const HAVE_CURRENT_DATA = 2;

/** A photo thrown onto the scene: its photo read, then given to the engine (again to a new one) */
export abstract class ProjectedImageBase extends Layer {
  /** @internal */
  constructor(map: GeoMap, options: ProjectedImageOptions) {
    super(map);
    readPhoto(options.image).then(
      (bitmap) => {
        if (this.removed) bitmap.close();
        else this.setBitmap(bitmap);
      },
      (error: unknown) =>
        map.failed(error, { layer: this, url: typeof options.image === 'string' ? options.image : undefined }, (e) =>
          console.warn('isard: projected image', e),
        ),
    );
    this.whenRemoved.push(() => this.getBitmap()?.close());
  }

  /** @internal The photo as read, set once it is */
  abstract setBitmap(bitmap: ImageBitmap | undefined): void;

  /** @internal */
  abstract getBitmap(): ImageBitmap | undefined;
}

/** A video in the scene: its element, its frames copied to the engine as they come, its metadata read */
export abstract class VideoBase extends Layer {
  /** The video element: the page's, or the one made for the URL */
  readonly element: HTMLVideoElement;
  /** Its metadata was given (`setKlvBytes`): what a URL still being read brings is no longer waited for */
  #klvGiven = false;

  /** @internal */
  constructor(map: GeoMap, { video, klv }: VideoOptions) {
    super(map);
    this.element = typeof video === 'string' ? playing(video) : video;
    if (typeof video === 'string') this.whenRemoved.push(() => stopped(this.element));
    this.whenRemoved.push(onFrames(this.element, () => this.copyFrame()));
    if (typeof klv === 'string') {
      fetchOk(klv)
        .then((response) => response.arrayBuffer())
        .then((bytes) => {
          if (!this.#klvGiven) this.setKlvBytes(bytes);
        })
        .catch((error: unknown) => {
          if (this.#klvGiven) return;
          map.failed(error, { layer: this, url: klv }, (e) => console.warn('isard: video metadata', e));
        });
    }
  }

  /** @internal */
  abstract setKlvBytes(bytes: ArrayBuffer | Uint8Array | undefined): void;

  /** @internal */
  abstract getKlvBytes(): ArrayBuffer | Uint8Array | undefined;

  /** @internal */
  abstract setCamera(camera: ProjectorCamera | undefined): void;

  /** @internal */
  abstract getCamera(): ProjectorCamera | undefined;

  /** @internal */
  abstract setCorners(corners: QuadCorners | undefined): void;

  /** @internal */
  abstract getCorners(): QuadCorners | undefined;

  /** @internal Given to an engine (again to a new one): its current frame copied at once, a paused video's too */
  override attach(engine: Engine): void {
    super.attach(engine);
    this.copyFrame();
  }

  /** @internal Its metadata given to the engine: the camera at the video's time */
  protected klvBytesChanged(bytes: ArrayBuffer | Uint8Array | undefined): void {
    this.#klvGiven = true;
    if (bytes !== undefined) this.sendTime();
  }

  /** @internal Thrown from a camera: its quad let go of, its frame copied again to the new place */
  protected cameraChanged(camera: ProjectorCamera | undefined): void {
    if (camera === undefined) return;
    if (this.getCorners() !== undefined) this.setCorners(undefined);
    this.copyFrame();
  }

  /** @internal Laid on a quad: its camera let go of, its frame copied again to the new place */
  protected cornersChanged(corners: QuadCorners | undefined): void {
    if (corners === undefined) return;
    if (this.getCamera() !== undefined) this.setCamera(undefined);
    this.copyFrame();
  }

  /** The video's time shown: a drone video's camera then the one of its metadata */
  private sendTime(): void {
    if (this.id < 0 || this.getKlvBytes() === undefined || this.getCamera() !== undefined) return;
    this.map.engine.setSceneImageTime(this.id, this.element.currentTime);
    this.map.requestRender();
  }

  /** Copies the video's current frame to the engine, once there is one */
  private copyFrame(): void {
    if (this.id < 0 || this.element.readyState < HAVE_CURRENT_DATA) return;
    this.sendTime();
    this.map.engine.setSceneImageFrame(this.id, copyable(this.map.engine, this.element));
  }
}

/** @internal Sends where a photo or a video is thrown from: undefined, nothing sent (a video on its quad, or from its
 * metadata's cameras) */
export const sendCamera = (engine: Engine, id: number, camera: ProjectorCamera | undefined): void => {
  if (camera !== undefined) engine.setSceneImagePlace(id, JSON.stringify({ camera }));
};

/** @internal Copies the photo to the engine, once read */
export const sendFrame = (engine: Engine, id: number, bitmap: ImageBitmap | undefined): void => {
  if (bitmap !== undefined) engine.setSceneImageFrame(id, bitmap);
};

/** @internal Sends the quad a video is laid on: undefined, nothing sent (thrown from its camera) */
export const sendCorners = (engine: Engine, id: number, corners: QuadCorners | undefined): void => {
  if (corners !== undefined) engine.setSceneImagePlace(id, JSON.stringify({ corners }));
};

/** @internal Sends a drone video's metadata, which the engine reads once and takes each frame's camera from */
export const sendKlv = (engine: Engine, id: number, klv: ArrayBuffer | Uint8Array | undefined): void => {
  if (klv !== undefined) engine.setSceneImageKlv(id, klv instanceof Uint8Array ? klv : new Uint8Array(klv));
};

/** @internal The packets the engine read, from their JSON */
export const packetsOf = (json: string | undefined): readonly KlvFrame[] | undefined =>
  json === undefined ? undefined : (JSON.parse(json) as KlvFrame[]);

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

/** The video as the engine can copy it: its frame through a canvas where its device copies no video */
const copyable = (engine: Engine, video: HTMLVideoElement): HTMLVideoElement | HTMLCanvasElement => {
  const device = engine.gpuDevice();

  return device && !copiesVideo(device, video) ? frameOf(video) : video;
};

/** The photo of `image` read into an image bitmap, its orientation (EXIF) applied, shrunk to `LARGEST` pixels a side */
const readPhoto = async (image: ProjectedImageOptions['image']): Promise<ImageBitmap> => {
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

const fetched = async (url: string): Promise<Blob> => (await fetchOk(url)).blob();

/** A video element for `url`, muted and looping, playing as soon as it can */
const playing = (url: string): HTMLVideoElement => {
  const video = document.createElement('video');

  video.crossOrigin = 'anonymous';
  video.muted = true;
  video.loop = true;
  video.playsInline = true;
  video.autoplay = true;
  checkUrl(url);
  video.src = url;
  void video.play().catch(() => {});

  return video;
};

/** Stops the video element made for a URL, its file let go of */
const stopped = (video: HTMLVideoElement): void => {
  video.pause();
  video.removeAttribute('src');
  video.load();
};

/** Calls `frame` at each new frame of the video (`requestVideoFrameCallback`; where the browser has none, at each
 * animation frame while it plays) and once its first frame is there; the function returned stops it */
const onFrames = (video: HTMLVideoElement, frame: () => void): (() => void) => {
  const request = (video as Partial<HTMLVideoElement>).requestVideoFrameCallback?.bind(video);
  let stopped = false;
  const next = () => {
    if (stopped) return;
    if (request || !video.paused) frame();
    if (request) request(next);
    else requestAnimationFrame(next);
  };
  const first = () => frame();

  video.addEventListener('loadeddata', first);
  video.addEventListener('seeked', first);
  if (request) request(next);
  else requestAnimationFrame(next);
  frame();

  return () => {
    stopped = true;
    video.removeEventListener('loadeddata', first);
    video.removeEventListener('seeked', first);
  };
};
