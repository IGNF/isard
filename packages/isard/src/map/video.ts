/** A video in the scene (`GeoMap.addVideo`), thrown onto it from a camera or laid on a quad: its frames copied to the
 * engine as they come, its camera or its corners given to it as numbers, set again in a new engine. */

import type { LonLat } from '../types.ts';
import type { Engine } from '../wasm/isard_webgpu.js';

/** A camera an image is thrown from, as it saw the scene */
export interface ProjectorCamera {
  /** Where it stands */
  position: LonLat;
  /** Metres above the ground (default 10) */
  height?: number;
  /** Metres it throws the image to (default 500) */
  range?: number;
  /** Degrees clockwise from north it looks (default 0) */
  direction?: number;
  /** Degrees above the horizon it looks, negative below (default 0) */
  tilt?: number;
  /** Degrees about its axis, its right side down (default 0) */
  roll?: number;
  /** Angle of view across, degrees (default 60) */
  fov?: number;
  /** Angle of view up and down, degrees (default: from `fov` and the video's width and height) */
  verticalFov?: number;
}

/** A corner of a quad in space: where it stands, and metres above the ground under the quad's middle (default 0) */
export type QuadCorner = [lon: number, lat: number, height?: number];

/** The four corners of a quad, from the image's top left, clockwise: a rectangle (a screen, a façade), or a quad in a
 * plane, the image laid on it in perspective */
export type QuadCorners = [topLeft: QuadCorner, topRight: QuadCorner, bottomRight: QuadCorner, bottomLeft: QuadCorner];

/** Where a video is in the scene: thrown from a camera, or laid on a quad */
export type VideoPlace =
  | {
      /** The camera it is thrown from: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden
       * where it does not see */
      camera: ProjectorCamera;
      corners?: never;
    }
  | {
      /** The quad it is laid on, hidden behind what stands before it */
      corners: QuadCorners;
      camera?: never;
    };

export type VideoOptions = VideoPlace & {
  /** The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted and looping.
   * From another origin, it must allow it (CORS) */
  video: HTMLVideoElement | string;
  /** 0 to 1 (default 1) */
  opacity?: number;
};

/** A video or a photo in the scene, given again to a new engine */
export interface InScene {
  /** @internal */
  attach(engine: Engine): void;
  /** @internal Its engine lost (freed by the map): let go of without calling it, attached again to the next */
  drop(): void;
  remove(): void;
}

/** What a video or a projected photo needs of its map */
export interface VideoHost {
  requestRender(): void;
  /** Forgets a removed video or photo */
  forget(item: InScene): void;
}

/** `HTMLMediaElement.HAVE_CURRENT_DATA`: a frame to copy */
const HAVE_CURRENT_DATA = 2;

/** A frame callback of the element, where it has them */
type FrameCallback = (callback: () => void) => number;

/** A video in the scene: its element (play it, pause it, seek it as any video), its camera or its quad, its opacity */
export class Video implements InScene {
  /** The video element: the page's, or the one made for the URL */
  readonly element: HTMLVideoElement;
  private place: VideoPlace;
  private opacity: number;
  private id = -1;
  /** Whether the engine has it as a quad (else a projector) */
  private quad = false;
  private engine: Engine | undefined;
  private readonly host: VideoHost;
  /** The element made here (for a URL), let go with the video */
  private readonly owned: boolean;
  private stopFrames: (() => void) | undefined;

  /** @internal */
  constructor(host: VideoHost, { video, opacity = 1, ...place }: VideoOptions) {
    this.host = host;
    this.place = place;
    this.opacity = opacity;
    this.owned = typeof video === 'string';
    this.element = typeof video === 'string' ? playing(video) : video;
    this.element.addEventListener('loadedmetadata', this.sendPlace);
  }

  /** Moves the camera, or turns it (a video on a quad then thrown from it) */
  setCamera(camera: ProjectorCamera): void {
    this.moveTo({ camera });
  }

  /** Moves the quad's corners (a video thrown from a camera then laid on it) */
  setCorners(corners: QuadCorners): void {
    this.moveTo({ corners });
  }

  /** 0 to 1 */
  setOpacity(opacity: number): void {
    this.opacity = opacity;
    this.sendPlace();
  }

  /** Takes the video off the map (the element made for a URL stopped) */
  remove(): void {
    this.detach();
    this.element.removeEventListener('loadedmetadata', this.sendPlace);
    if (this.owned) {
      this.element.pause();
      this.element.removeAttribute('src');
      this.element.load();
    }
    this.host.forget(this);
  }

  /** @internal Given to `engine`, a new one (the GPU lost and given back) or the first: its frames copied as they come */
  attach(engine: Engine): void {
    this.detach();
    this.engine = engine;
    this.quad = isQuad(this.place);
    this.id = this.quad
      ? engine.addQuad(this.numbers(), this.opacity)
      : engine.addProjector(this.numbers(), this.opacity);
    this.stopFrames = onFrames(this.element, () => {
      if (!this.engine || this.element.readyState < HAVE_CURRENT_DATA) return;
      if (this.quad) this.engine.setQuadImage(this.id, this.element);
      else this.engine.setProjectorImage(this.id, this.element);
    });
  }

  /** @internal */
  drop(): void {
    this.stopFrames?.();
    this.stopFrames = undefined;
    this.engine = undefined;
    this.id = -1;
  }

  private detach(): void {
    this.stopFrames?.();
    this.stopFrames = undefined;
    if (this.engine && this.id >= 0) {
      if (this.quad) this.engine.removeQuad(this.id);
      else this.engine.removeProjector(this.id);
    }
    this.engine = undefined;
    this.id = -1;
  }

  /** Its new place: given to the engine as it stands, or anew from a camera to a quad or back */
  private moveTo(place: VideoPlace): void {
    this.place = place;
    if (this.engine && isQuad(place) !== this.quad) {
      this.attach(this.engine);
      this.host.requestRender();
    } else {
      this.sendPlace();
    }
  }

  private readonly sendPlace = (): void => {
    if (!this.engine || this.id < 0) return;
    if (this.quad) this.engine.setQuad(this.id, this.numbers(), this.opacity);
    else this.engine.setProjector(this.id, this.numbers(), this.opacity);
    this.host.requestRender();
  };

  /** Its place as the engine takes it: a quad's corners (longitude, latitude, height each), or the camera (longitude,
   * latitude, height, range, heading, tilt, roll, angles across and up) */
  private numbers(): Float64Array {
    if (isQuad(this.place)) {
      return Float64Array.from(this.place.corners.flatMap(([lon, lat, height = 0]) => [lon, lat, height]));
    }

    return cameraNumbers(this.place.camera, this.element.videoWidth, this.element.videoHeight);
  }
}

/** A camera as the engine takes it (`addProjector`): longitude, latitude, height, range, heading, tilt, roll, angles
 * across and up; the angle up from the angle across and the image's `width` and `height` (16:9 before they are known) */
export const cameraNumbers = (camera: ProjectorCamera, width: number, height: number): Float64Array => {
  const { position, height: above = 10, range = 500, direction = 0, tilt = 0, roll = 0, fov = 60 } = camera;
  const aspect = width > 0 && height > 0 ? height / width : 9 / 16;
  const up = camera.verticalFov ?? (2 * Math.atan(Math.tan((fov * Math.PI) / 360) * aspect) * 180) / Math.PI;

  return Float64Array.of(position[0], position[1], above, range, direction, tilt, roll, fov, up);
};

const isQuad = (place: VideoPlace): place is Extract<VideoPlace, { corners: QuadCorners }> =>
  place.corners !== undefined;

/** A video element for `url`, muted and looping, playing as soon as it can */
const playing = (url: string): HTMLVideoElement => {
  const video = document.createElement('video');

  video.crossOrigin = 'anonymous';
  video.muted = true;
  video.loop = true;
  video.playsInline = true;
  video.autoplay = true;
  video.src = url;
  void video.play().catch(() => {});

  return video;
};

/** Calls `frame` at each new frame of the video (`requestVideoFrameCallback`; where the browser has none, at each
 * animation frame while it plays) and once its first frame is there; the function returned stops it */
const onFrames = (video: HTMLVideoElement, frame: () => void): (() => void) => {
  const callback: unknown = Reflect.get(video, 'requestVideoFrameCallback');
  const request: FrameCallback | undefined =
    typeof callback === 'function' ? (next) => callback.call(video, next) : undefined;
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
