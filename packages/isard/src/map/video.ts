/** A video in the scene (`GeoMap.addVideo`), thrown onto it from a camera or laid on a quad: its frames copied to the
 * engine as they come, its camera or its corners given to it as numbers, set again in a new engine. */

import { type KlvFrame, klvCameraAt, parseKlv } from '../data/klv.ts';
import type { LonLat } from '../types.ts';
import { request } from '../util/fetch.ts';
import { checkUrl } from '../util/requests.ts';
import type { Engine } from '../wasm/isard_webgpu.js';
import { type InScene, type SceneHost, type SceneTarget, sceneTarget } from './in-scene.ts';

/** A camera an image is thrown from, as it saw the scene */
export interface ProjectorCamera {
  /** Where it stands */
  position: LonLat;
  /** Metres above the ground (default 10), or above sea level */
  height?: number;
  /** What `height` is above: `'ground'`, the relief under it (the default), or `'sea'` (an aircraft's altitude) */
  altitudeReference?: 'ground' | 'sea';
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
      klv?: never;
    }
  | {
      /** The quad it is laid on, hidden behind what stands before it */
      corners: QuadCorners;
      camera?: never;
      klv?: never;
    }
  | {
      /** Its metadata (MISB ST 0601), each frame thrown from the camera it was taken from as the video plays: the
       * video's own MPEG-TS file or a stream of KLV packets (a URL, its bytes), or the packets read (`parseKlv`) */
      klv: string | ArrayBuffer | Uint8Array | readonly KlvFrame[];
      camera?: never;
      corners?: never;
    };

export type VideoOptions = VideoPlace & {
  /** The video: an element of the page (its source a file, an HLS or WebRTC stream), or a URL played muted and looping.
   * From another origin, it must allow it (CORS) */
  video: HTMLVideoElement | string;
  /** 0 to 1 (default 1) */
  opacity?: number;
};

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
  /** The engine's calls for it, a projector's or a quad's; none while it has no engine */
  private target: SceneTarget | undefined;
  private readonly host: SceneHost;
  /** The element made here (for a URL), let go with the video */
  private readonly owned: boolean;
  private stopFrames: (() => void) | undefined;
  /** Its metadata's packets, once read (`klv`) */
  private frames: readonly KlvFrame[] | undefined;

  /** @internal */
  constructor(host: SceneHost, { video, opacity = 1, ...place }: VideoOptions) {
    this.host = host;
    this.place = place;
    this.opacity = opacity;
    this.owned = typeof video === 'string';
    this.element = typeof video === 'string' ? playing(video) : video;
    this.element.addEventListener('loadedmetadata', this.sendPlace);
    if ('klv' in place && place.klv !== undefined) this.read(place.klv);
  }

  /** The packets of its metadata, as soon as they are read (fetched first from a URL) */
  get klv(): readonly KlvFrame[] | undefined {
    return this.frames;
  }

  /** Its metadata read, its frames thrown from its cameras as it plays */
  private read(klv: NonNullable<Extract<VideoPlace, { klv: unknown }>['klv']>): void {
    const frames = (bytes: ArrayBuffer | Uint8Array) => {
      this.frames = parseKlv(bytes);
      this.sendPlace();
    };

    if (typeof klv === 'string') {
      void request(klv)
        .then((response) => response.arrayBuffer())
        .then(frames)
        .catch(() => {});
    } else if (klv instanceof ArrayBuffer || klv instanceof Uint8Array) {
      frames(klv);
    } else {
      this.frames = klv;
    }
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

    const target = sceneTarget(engine, isQuad(this.place));

    this.target = target;
    this.id = target.add(this.numbers(), this.opacity);
    this.stopFrames = onFrames(this.element, () => {
      if (this.element.readyState < HAVE_CURRENT_DATA) return;
      // Its camera at this frame's time, from its metadata
      if (this.frames) this.sendPlace();
      this.target?.image(this.id, this.element);
    });
  }

  /** @internal */
  drop(): void {
    this.stopFrames?.();
    this.stopFrames = undefined;
    this.target = undefined;
    this.id = -1;
  }

  private detach(): void {
    if (this.target && this.id >= 0) this.target.remove(this.id);
    this.drop();
  }

  /** Its new place: given to the engine as it stands, or anew from a camera to a quad or back */
  private moveTo(place: VideoPlace): void {
    this.place = place;
    if (this.target && isQuad(place) !== this.target.quad) {
      this.attach(this.target.engine);
      this.host.requestRender();
    } else {
      this.sendPlace();
    }
  }

  private readonly sendPlace = (): void => {
    if (!this.target || this.id < 0) return;
    this.target.set(this.id, this.numbers(), this.opacity);
    this.host.requestRender();
  };

  /** Its place as the engine takes it: a quad's corners (longitude, latitude, height each), or the camera (longitude,
   * latitude, height, range, heading, tilt, roll, angles across and up) */
  private numbers(): Float64Array {
    if (isQuad(this.place)) {
      return Float64Array.from(this.place.corners.flatMap(([lon, lat, height = 0]) => [lon, lat, height]));
    }

    const camera = this.place.camera ?? this.frameCamera();

    return cameraNumbers(camera, this.element.videoWidth, this.element.videoHeight);
  }

  /** The camera of the frame shown, from its metadata; none known yet, thrown from nowhere (nothing drawn) */
  private frameCamera(): ProjectorCamera {
    const at = klvCameraAt(this.frames ?? [], this.element.currentTime, (lonLat) => this.host.elevationAt(lonLat));

    return at ?? { position: [0, 0], range: 1, fov: 1 };
  }
}

/** A camera as the engine takes it (`addProjector`): longitude, latitude, height, range, heading, tilt, roll, angles
 * across and up, 1 for a height above sea level; the angle up from the angle across and the image's `width` and `height` (16:9 before they are known) */
export const cameraNumbers = (camera: ProjectorCamera, width: number, height: number): Float64Array => {
  const { position, height: above = 10, range = 500, direction = 0, tilt = 0, roll = 0, fov = 60 } = camera;
  const sea = camera.altitudeReference === 'sea' ? 1 : 0;
  const aspect = width > 0 && height > 0 ? height / width : 9 / 16;
  const up = camera.verticalFov ?? (2 * Math.atan(Math.tan((fov * Math.PI) / 360) * aspect) * 180) / Math.PI;

  return Float64Array.of(position[0], position[1], above, range, direction, tilt, roll, fov, up, sea);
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
  checkUrl(url);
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
