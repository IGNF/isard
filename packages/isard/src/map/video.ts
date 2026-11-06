/** A video thrown onto the scene from a camera (`GeoMap.addVideo`): its frames copied to the engine as they come, its
 * camera given to it as numbers, set again in a new engine. */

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

export interface VideoOptions {
  /** The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted and looping.
   * From another origin, it must allow it (CORS) */
  video: HTMLVideoElement | string;
  /** The camera it is thrown from: on the relief, the 3D Tiles, the extrusions and the models it sees, hidden where it
   * does not see */
  camera: ProjectorCamera;
  /** 0 to 1 (default 1) */
  opacity?: number;
}

/** What a video needs of its map */
export interface VideoHost {
  requestRender(): void;
  /** Forgets a removed video */
  forget(video: Video): void;
}

/** `HTMLMediaElement.HAVE_CURRENT_DATA`: a frame to copy */
const HAVE_CURRENT_DATA = 2;

/** A frame callback of the element, where it has them */
type FrameCallback = (callback: () => void) => number;

/** A video thrown onto the scene: its element (play it, pause it, seek it as any video), its camera and opacity */
export class Video {
  /** The video element: the page's, or the one made for the URL */
  readonly element: HTMLVideoElement;
  private camera: ProjectorCamera;
  private opacity: number;
  private id = -1;
  private engine: Engine | undefined;
  private readonly host: VideoHost;
  /** The element made here (for a URL), let go with the video */
  private readonly owned: boolean;
  private stopFrames: (() => void) | undefined;

  /** @internal */
  constructor(host: VideoHost, { video, camera, opacity = 1 }: VideoOptions) {
    this.host = host;
    this.camera = camera;
    this.opacity = opacity;
    this.owned = typeof video === 'string';
    this.element = typeof video === 'string' ? playing(video) : video;
    this.element.addEventListener('loadedmetadata', this.sendCamera);
  }

  /** Moves the camera, or turns it */
  setCamera(camera: ProjectorCamera): void {
    this.camera = camera;
    this.sendCamera();
  }

  /** 0 to 1 */
  setOpacity(opacity: number): void {
    this.opacity = opacity;
    this.sendCamera();
  }

  /** Takes the video off the map (the element made for a URL stopped) */
  remove(): void {
    this.detach();
    this.element.removeEventListener('loadedmetadata', this.sendCamera);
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
    this.id = engine.addProjector(this.numbers(), this.opacity);
    this.stopFrames = onFrames(this.element, () => {
      if (this.engine && this.element.readyState >= HAVE_CURRENT_DATA) {
        this.engine.setProjectorImage(this.id, this.element);
      }
    });
  }

  private detach(): void {
    this.stopFrames?.();
    this.stopFrames = undefined;
    if (this.engine && this.id >= 0) this.engine.removeProjector(this.id);
    this.engine = undefined;
    this.id = -1;
  }

  private readonly sendCamera = (): void => {
    if (!this.engine || this.id < 0) return;
    this.engine.setProjector(this.id, this.numbers(), this.opacity);
    this.host.requestRender();
  };

  /** The camera as the engine takes it: longitude, latitude, height, range, heading, tilt, roll, angles across and up */
  private numbers(): Float64Array {
    const { position, height = 10, range = 500, direction = 0, tilt = 0, roll = 0, fov = 60 } = this.camera;
    const { videoWidth, videoHeight } = this.element;
    // The angle up from the angle across and the image's shape, once its size is known
    const aspect = videoWidth > 0 && videoHeight > 0 ? videoHeight / videoWidth : 9 / 16;
    const up = this.camera.verticalFov ?? (2 * Math.atan(Math.tan((fov * Math.PI) / 360) * aspect) * 180) / Math.PI;

    return Float64Array.of(position[0], position[1], height, range, direction, tilt, roll, fov, up);
  }
}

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
